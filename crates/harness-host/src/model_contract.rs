// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The model client contract: what every [`ModelClient`] must do, run
//! against a [`Bench`]. [`crate::ScriptedModel`] passes it here with
//! every case; an engine's client runs the same suite, naming the cases
//! its server cannot arrange.
//!
//! The suite awaits nothing but the client's own streams, so it runs on
//! any executor and keeps no clock: a client that never ends a stream
//! hangs the case, and the caller sets the time limit.

use crate::traits::{CancelToken, ModelClient};
use harness_core::future::{next, BoxFuture};
use harness_core::runtime::errors;
use harness_core::{ErrorInfo, Params, Reasoning, Usage};
use harness_log::history::SUMMARY_PROMPT;
use harness_log::{Message, ModelEvent, ModelRequest, Part, RequestHints, Role};
use std::sync::Arc;

/// A condition the suite asks a backend to arrange for one request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    /// The server cannot be reached, or drops the connection.
    Unreachable,
    /// The server does not answer in time.
    Timeout,
    /// The server is busy.
    Overloaded,
    /// The server limits the rate and names a wait.
    RateLimited {
        /// The wait it names, in milliseconds.
        retry_after_ms: u64,
    },
    /// The server finds the request malformed.
    BadRequest,
    /// The request names a model the server does not have; the suite
    /// sends such a name.
    UnknownModel,
    /// The request is longer than the model's context; the suite sends
    /// one estimated at one and a half times the reported context.
    Overflow,
}

/// What the suite needs from a backend under test.
pub trait Bench: Sync {
    /// The client.
    fn client(&self) -> Arc<dyn ModelClient>;
    /// A model name the client serves.
    fn model(&self) -> String;
    /// Arrange `condition` for the next request. `false`: this backend
    /// cannot arrange it; the case is recorded as skipped.
    fn arrange(&self, condition: Condition) -> bool;
    /// True when the backend reuses a prefix between requests.
    fn caches(&self) -> bool;
}

/// The cases, in run order.
pub const CASES: &[&str] = &[
    "text_then_done_with_usage",
    "cancel_ends_the_stream",
    "second_request_reports_cached_tokens",
    "summary_shaped_request_reuses_cache",
    "overflow_maps_to_context_overflow",
    "unreachable_is_transient",
    "timeout_is_transient",
    "overloaded_is_transient",
    "rate_limit_carries_retry_after",
    "bad_request_is_not_transient",
    "unknown_model_is_not_transient",
    "caps_report_context_and_rate",
];

/// What a run did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// The cases that ran, passed or failed.
    pub ran: Vec<&'static str>,
    /// (case, the condition or capability that was missing).
    pub skipped: Vec<(&'static str, &'static str)>,
    /// (case, what was wrong).
    pub failed: Vec<(&'static str, String)>,
}

impl Report {
    /// Panics unless nothing failed, `ran` plus `skipped` is [`CASES`]
    /// in order, and every skipped case is named in `may_skip`.
    pub fn assert_complete(&self, may_skip: &[&str]) {
        assert!(self.failed.is_empty(), "model contract: {:?}", self.failed);
        let (mut ran, mut skipped) = (self.ran.iter(), self.skipped.iter());
        let (mut r, mut s) = (ran.next(), skipped.next());
        for case in CASES {
            if r == Some(case) {
                r = ran.next();
            } else if s.is_some_and(|(name, _)| name == case) {
                let allowed = may_skip.contains(case);
                assert!(allowed, "model contract: {case} was skipped");
                s = skipped.next();
            } else {
                panic!("model contract: {case} did not run in its place");
            }
        }
        assert_eq!((r, s), (None, None), "model contract: a case ran twice");
    }
}

/// How a case ended without failing.
enum Outcome {
    Passed,
    Skipped(&'static str),
}

type Case = Result<Outcome, String>;

/// The cached cases skip with this when the backend keeps no prefix.
const NO_CACHE: &str = "no prefix cache";

/// Runs every case. Awaits only the client's own stream.
pub fn run<'a>(bench: &'a dyn Bench) -> BoxFuture<'a, Report> {
    Box::pin(async move {
        let mut report = Report::default();
        for &case in CASES {
            match one(bench, case).await {
                Ok(Outcome::Skipped(missing)) => {
                    report.skipped.push((case, missing));
                    continue;
                }
                Ok(Outcome::Passed) => {}
                Err(wrong) => report.failed.push((case, wrong)),
            }
            report.ran.push(case);
        }
        report
    })
}

async fn one(bench: &dyn Bench, case: &'static str) -> Case {
    use Condition::*;
    let error = |condition, code, transient| fails(bench, condition, code, transient);
    match case {
        "text_then_done_with_usage" => text(bench).await,
        "cancel_ends_the_stream" => cancel(bench).await,
        "second_request_reports_cached_tokens" => second(bench).await,
        "summary_shaped_request_reuses_cache" => summary(bench).await,
        "overflow_maps_to_context_overflow" => {
            error(Overflow, errors::CONTEXT_OVERFLOW, false).await
        }
        "unreachable_is_transient" => error(Unreachable, errors::MODEL_UNREACHABLE, true).await,
        "timeout_is_transient" => error(Timeout, errors::MODEL_TIMEOUT, true).await,
        "overloaded_is_transient" => error(Overloaded, errors::MODEL_OVERLOADED, true).await,
        "rate_limit_carries_retry_after" => {
            let limited = RateLimited {
                retry_after_ms: 3_000,
            };
            error(limited, errors::MODEL_RATE_LIMITED, true).await
        }
        "bad_request_is_not_transient" => error(BadRequest, errors::MODEL_BAD_REQUEST, false).await,
        "unknown_model_is_not_transient" => error(UnknownModel, errors::MODEL_UNKNOWN, false).await,
        "caps_report_context_and_rate" => caps(bench),
        other => Err(format!("no case named {other}")),
    }
}

/// A message of one text.
fn says(role: Role, text: &str) -> Message {
    Message {
        role,
        content: vec![Part::Text { text: text.into() }],
    }
}

/// A request for `messages` under the cache key `key`.
fn request(bench: &dyn Bench, key: &str, messages: Vec<Message>) -> ModelRequest {
    ModelRequest {
        model: bench.model(),
        params: Params {
            max_output_tokens: 32,
            reasoning: Reasoning::Off,
            options: Default::default(),
        },
        system: "You answer in one short sentence.".into(),
        messages,
        tools: Vec::new(),
        prefill: false,
        privacy: Vec::new(),
        redacted: Vec::new(),
        as_of: 0,
        hints: RequestHints {
            stable_prefix: None,
            cache_key: Some(key.into()),
        },
    }
}

/// Ordinary prose estimated at `tokens` or a little more.
fn prose(tokens: u64) -> String {
    const LINE: &str = "The ferry leaves the north pier at nine and is back before dark. ";
    LINE.repeat((tokens as usize * 4).div_ceil(LINE.len()) + 1)
}

/// What a stream that ended without an error said.
struct Answer {
    text: String,
    usage: Usage,
}

/// Reads a stream to its end. A stream must end in `Done` or an error,
/// and yield nothing after it.
async fn read(
    bench: &dyn Bench,
    request: ModelRequest,
) -> Result<Result<Answer, ErrorInfo>, String> {
    let mut stream = bench.client().stream(request, CancelToken::new());
    let mut text = String::new();
    let mut end = None;
    while let Some(item) = next(&mut stream).await {
        if end.is_some() {
            return Err(format!("the stream went on after its end: {item:?}"));
        }
        match item {
            Ok(ModelEvent::Text(t)) => text.push_str(&t),
            Ok(ModelEvent::Done { usage, .. }) => {
                let text = std::mem::take(&mut text);
                end = Some(Ok(Answer { text, usage }));
            }
            Ok(_) => {}
            Err(e) => end = Some(Err(e)),
        }
    }
    end.ok_or_else(|| "the stream ended with neither a finish nor an error".into())
}

async fn answer(bench: &dyn Bench, request: ModelRequest) -> Result<Answer, String> {
    let ended = read(bench, request).await?;
    ended.map_err(|e| format!("the request failed: {e:?}"))
}

async fn text(bench: &dyn Bench) -> Case {
    let ask = vec![says(Role::User, "Say hello.")];
    let a = answer(bench, request(bench, "contract:text", ask)).await?;
    if a.text.is_empty() {
        return Err("the reply has no text".into());
    }
    if a.usage.input_tokens == 0 || a.usage.output_tokens == 0 {
        return Err(format!("usage was not reported: {:?}", a.usage));
    }
    Ok(Outcome::Passed)
}

async fn cancel(bench: &dyn Bench) -> Case {
    let ask = vec![says(Role::User, "Count from one to one hundred.")];
    let token = CancelToken::new();
    let request = request(bench, "contract:cancel", ask);
    let mut stream = bench.client().stream(request, token.clone());
    if next(&mut stream).await.is_none() {
        return Err("the stream yielded nothing".into());
    }
    token.cancel();
    // What was on its way may still come; the stream has to end.
    while next(&mut stream).await.is_some() {}
    Ok(Outcome::Passed)
}

async fn second(bench: &dyn Bench) -> Case {
    if !bench.caches() {
        return Ok(Outcome::Skipped(NO_CACHE));
    }
    let key = "contract:second";
    let mut said = vec![says(Role::User, &prose(500))];
    answer(bench, request(bench, key, said.clone())).await?;
    said.push(says(Role::Assistant, "It leaves at nine."));
    said.push(says(Role::User, "And when is it back?"));
    let a = answer(bench, request(bench, key, said)).await?;
    match a.usage.cached_tokens {
        0 => Err("the second request reports no cached tokens".into()),
        _ => Ok(Outcome::Passed),
    }
}

/// A summary step's request is the conversation it follows and one user
/// message: nearly all of it is already in the server's cache.
async fn summary(bench: &dyn Bench) -> Case {
    if !bench.caches() {
        return Ok(Outcome::Skipped(NO_CACHE));
    }
    let key = "contract:summary";
    let reply = request(bench, key, vec![says(Role::User, &prose(2_000))]);
    let shared = reply.estimate_tokens();
    let mut asked = reply.clone();
    asked.messages.push(says(Role::User, SUMMARY_PROMPT));
    answer(bench, reply).await?;
    let cached = answer(bench, asked).await?.usage.cached_tokens;
    if cached < shared * 9 / 10 {
        return Err(format!("{cached} of {shared} shared tokens were cached"));
    }
    Ok(Outcome::Passed)
}

/// The name of a condition, for a skipped case.
fn name(condition: Condition) -> &'static str {
    match condition {
        Condition::Unreachable => "unreachable",
        Condition::Timeout => "timeout",
        Condition::Overloaded => "overloaded",
        Condition::RateLimited { .. } => "rate_limited",
        Condition::BadRequest => "bad_request",
        Condition::UnknownModel => "unknown_model",
        Condition::Overflow => "overflow",
    }
}

async fn fails(bench: &dyn Bench, condition: Condition, code: &str, transient: bool) -> Case {
    if !bench.arrange(condition) {
        return Ok(Outcome::Skipped(name(condition)));
    }
    let mut ask = "Say hello.".to_owned();
    if condition == Condition::Overflow {
        let context = bench.client().caps(&bench.model()).context_tokens;
        ask = prose(context * 3 / 2);
    }
    let mut request = request(bench, "contract:errors", vec![says(Role::User, &ask)]);
    if condition == Condition::UnknownModel {
        request.model = "contract:no-such-model".into();
    }
    let e = match read(bench, request).await? {
        Ok(a) => return Err(format!("the model answered {:?}", a.text)),
        Err(e) => e,
    };
    let wait = match condition {
        Condition::RateLimited { retry_after_ms } => Some(retry_after_ms),
        // Any other error may name a wait of its own.
        _ => e.retry_after_ms,
    };
    if (e.code.as_str(), e.transient, e.retry_after_ms) != (code, transient, wait) {
        return Err(format!("wanted {code}, transient {transient}, got {e:?}"));
    }
    Ok(Outcome::Passed)
}

fn caps(bench: &dyn Bench) -> Case {
    let caps = bench.client().caps(&bench.model());
    if caps.context_tokens == 0 {
        return Err("no context size is reported".into());
    }
    match caps.tokens_per_kchar {
        None => Err("no measured token rate is reported".into()),
        // Outside this, the measurement is wrong, not the tokenizer.
        Some(r) if !(50..=1_000).contains(&r) => Err(format!("a rate of {r} per 1,000 letters")),
        Some(_) => Ok(Outcome::Passed),
    }
}

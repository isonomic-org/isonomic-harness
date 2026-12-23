// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Model faults by name, as the events the scripted model yields, and a
//! seeded mix of them for long runs.

use super::scripted::{done, Reply, CONTEXT_OVERFLOW};
use harness_core::future::Stream;
use harness_core::{runtime, Clock, ErrorInfo, Millis};
use harness_log::{ModelEvent, ModelStop};
use std::collections::VecDeque;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

/// A way a model stream goes wrong, as the events the scripted model yields.
#[derive(Clone, Debug, PartialEq)]
pub enum ModelFault {
    /// The stream fails before any event: `model.unreachable`.
    ResetBeforeFirst,
    /// Text, then the stream fails: `model.stream_closed`.
    DisconnectAfterPartial(String),
    /// Text, then the stream ends with no final event.
    EndWithoutDone(String),
    /// A final event with no content.
    Empty,
    /// Nothing, for good.
    Stall,
    /// A tool call whose input is not JSON, then the final event.
    Malformed {
        /// The tool.
        tool: String,
        /// The raw input text.
        raw: String,
    },
    /// The stream fails with `model.rate_limited`; `retry_ms` is in the message.
    RateLimit(u64),
    /// The stream fails with `model.server_error`.
    ServerError,
    /// The stream fails with `context.overflow`.
    Overflow,
    /// Text, then the final event with stop `MaxTokens`.
    MaxTokens(String),
    /// The reply `text`, held until the clock has moved `ms`.
    Slow {
        /// How long.
        ms: u64,
        /// The reply text.
        text: String,
    },
}

fn text(t: &str) -> Result<ModelEvent, ErrorInfo> {
    Ok(ModelEvent::Text(t.to_owned()))
}

impl ModelFault {
    /// The scripted reply for this fault. `Slow` needs the clock.
    pub fn reply(&self, clock: &Arc<dyn Clock>) -> Reply {
        use ModelFault::*;
        let fails = |code: &str, message: &str| -> Result<ModelEvent, ErrorInfo> {
            Err(ErrorInfo::transient(code, message))
        };
        let events = match self {
            ResetBeforeFirst => vec![fails(
                runtime::errors::MODEL_UNREACHABLE,
                "The model server could not be reached.",
            )],
            DisconnectAfterPartial(t) => vec![
                text(t),
                fails("model.stream_closed", "The model stream closed early."),
            ],
            EndWithoutDone(t) => vec![text(t)],
            Empty => vec![Ok(done(ModelStop::End))],
            Stall => return Reply::Hang(Vec::new()),
            Malformed { tool, raw } => vec![
                Ok(ModelEvent::ToolCall {
                    tool: tool.clone(),
                    input: raw.clone(),
                }),
                Ok(done(ModelStop::ToolUse)),
            ],
            RateLimit(ms) => vec![fails(
                runtime::errors::MODEL_RATE_LIMITED,
                &format!("The model server is busy. Retry after {ms} ms."),
            )],
            ServerError => vec![fails("model.server_error", "The model server failed.")],
            Overflow => vec![Err(ErrorInfo::new(
                CONTEXT_OVERFLOW,
                "The request is larger than the model's context.",
            ))],
            MaxTokens(t) => vec![text(t), Ok(done(ModelStop::MaxTokens))],
            Slow { ms, text: t } => {
                return Reply::Stream(Box::pin(Held {
                    clock: clock.clone(),
                    ms: *ms,
                    start: None,
                    events: vec![text(t), Ok(done(ModelStop::End))].into(),
                }))
            }
        };
        Reply::Events(events)
    }

    /// A short name: `reset`, `partial`, `no_done`, `empty`, `stall`,
    /// `malformed`, `rate_limit`, `server_error`, `overflow`, `max_tokens`, `slow`.
    pub fn name(&self) -> &'static str {
        use ModelFault::*;
        match self {
            ResetBeforeFirst => "reset",
            DisconnectAfterPartial(_) => "partial",
            EndWithoutDone(_) => "no_done",
            Empty => "empty",
            Stall => "stall",
            Malformed { .. } => "malformed",
            RateLimit(_) => "rate_limit",
            ServerError => "server_error",
            Overflow => "overflow",
            MaxTokens(_) => "max_tokens",
            Slow { .. } => "slow",
        }
    }
}

/// A stream that stays pending until the clock has moved `ms` past its
/// first poll, then yields its events. It does not keep or wake the
/// waker: it relies on its driver polling it again on its own, as the
/// host's test drivers do, and would stall under an executor that waits
/// for a wake.
struct Held {
    clock: Arc<dyn Clock>,
    ms: u64,
    start: Option<Millis>,
    events: VecDeque<Result<ModelEvent, ErrorInfo>>,
}

impl Stream for Held {
    type Item = Result<ModelEvent, ErrorInfo>;

    fn poll_next(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let me = self.get_mut();
        let now = me.clock.now_ms();
        let start = *me.start.get_or_insert(now);
        if now < start + me.ms {
            return Poll::Pending;
        }
        Poll::Ready(me.events.pop_front())
    }
}

/// One entry of a mix: a fault, or `None` for a plain reply.
pub type MixEntry = Option<ModelFault>;

/// The mix's rows: a weight out of 100 and what it draws.
fn rows() -> [(u32, MixEntry); 12] {
    use ModelFault::*;
    [
        (48, None),
        (
            10,
            Some(Slow {
                ms: 1000,
                text: "slow".into(),
            }),
        ),
        (10, Some(DisconnectAfterPartial("half".into()))),
        (5, Some(ResetBeforeFirst)),
        (5, Some(EndWithoutDone("half".into()))),
        (5, Some(Empty)),
        (5, Some(RateLimit(2000))),
        (4, Some(ServerError)),
        (2, Some(Stall)),
        (2, Some(MaxTokens("cut".into()))),
        (2, Some(Overflow)),
        (
            2,
            Some(Malformed {
                tool: "now".into(),
                raw: "{\"zone\": ".into(),
            }),
        ),
    ]
}

/// `n` entries drawn with fixed weights from `seed`: plain replies 48 in
/// 100, `Slow` and `DisconnectAfterPartial` 10 each, `ResetBeforeFirst`,
/// `EndWithoutDone`, `Empty` and `RateLimit` 5 each, `ServerError` 4,
/// `Stall`, `MaxTokens`, `Overflow` and `Malformed` 2 each.
pub fn mix(seed: u64, n: usize) -> Vec<MixEntry> {
    let rows = rows();
    let mut lcg = Lcg(seed);
    (0..n)
        .map(|_| {
            let r = lcg.below(100);
            let mut total = 0;
            for (weight, entry) in &rows {
                total += weight;
                if total > r {
                    return entry.clone();
                }
            }
            unreachable!("the weights add up to 100")
        })
        .collect()
}

/// The generator behind [`mix`]: state = state * 6364136223846793005 + 1442695040888963407.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lcg(pub u64);

impl Lcg {
    /// The next value: the high 32 bits of the new state.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 32) as u32
    }

    /// A value in `0..bound`.
    pub fn below(&mut self, bound: u32) -> u32 {
        ((u64::from(self.next()) * u64::from(bound)) >> 32) as u32
    }
}

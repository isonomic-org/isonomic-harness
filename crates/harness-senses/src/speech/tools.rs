// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `audio_transcribe` and `speak`: the checks in order, then the listener
//! or the speaker, then the result's lines.

use super::{validate, Shared, SpeakSpec, SPEAK_MAX};
use crate::listener::{choose_role, default_order, may_start, Need};
use crate::listener::{FileAsk, FileText};
use crate::transcript::clean;
use crate::transcript::render::clock;
use crate::SenseError;
use harness_core::access::{Access, PreviewItem, Scope, Subjects};
use harness_core::future::BoxFuture;
use harness_core::kits::speech::{SPEAKER, SPEECH_SPECS};
use harness_core::offer::KitMember;
use harness_core::senses::errors;
use harness_core::speech_text::{speech_estimate_ms, speech_text};
use harness_core::*;
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::future::poll_fn;
use std::sync::Arc;
use std::task::Poll;

/// The seconds a call covers when it names none, and the most.
const LIMITS: (u32, u32) = (300, 900);

/// An audio file the session may read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioFile {
    /// The resolved path, for the speech worker. Never in a result.
    pub path: String,
    /// The file's name, for the card and the progress line.
    pub name: String,
}

/// Resolves a model's path to a file inside a linked folder. The host
/// implements it over the files kit; tests use a map.
pub trait AudioFiles: Send + Sync {
    /// The file and the access to judge the call on. Failures are the
    /// files kit's results: `files.outside_folder`, `files.not_linked`,
    /// `files.not_found`.
    fn resolve<'a>(
        &'a self,
        cx: &'a ToolCtx,
        path: &'a str,
    ) -> BoxFuture<'a, Result<(AudioFile, Access), ToolDone>>;
}

fn failed(e: SenseError) -> ToolDone {
    ToolDone::error(e.code, &e.message)
}

fn text_field<'a>(input: &'a Value, key: &str) -> &'a str {
    input.get(key).and_then(Value::as_str).unwrap_or("")
}

/// `start` and `limit` of a call, clamped.
fn range(input: &Value) -> (u32, u32) {
    let int = |k| match input.get(k) {
        Some(Value::Number(Number::Unsigned(n))) => Some(i64::try_from(*n).unwrap_or(i64::MAX)),
        Some(Value::Number(Number::Signed(n))) => Some(*n),
        _ => None,
    };
    let start = int("start").unwrap_or(0).clamp(0, i64::from(u32::MAX));
    let limit = match int("limit") {
        Some(n) if n >= 1 => n.min(i64::from(LIMITS.1)),
        _ => i64::from(LIMITS.0),
    };
    (start as u32, limit as u32)
}

fn secs(s: u32) -> String {
    clock(u64::from(s) * 1_000)
}

/// The result of a range: its header, a line per paragraph, and where the
/// next call starts. Each paragraph is cleaned as a live final is: one
/// line, nothing hidden in it.
pub(super) fn transcript_text(t: &FileText) -> String {
    let language = t.language.as_deref().unwrap_or("unknown");
    let (from, to) = (secs(t.from_s), secs(t.to_s));
    let mut out = format!(
        "audio {from}-{to} of {}, language {language}",
        secs(t.total_s)
    );
    if t.paragraphs.is_empty() {
        out.push_str("\n(no speech)");
    }
    for (at, text) in &t.paragraphs {
        out.push_str(&format!("\n[{}] {}", secs(*at), clean(text)));
    }
    if t.to_s < t.total_s {
        out.push_str(&format!("\nmore: start={}", t.to_s));
    }
    out
}

/// `audio_transcribe`.
pub(super) struct TranscribeTool(pub(super) Arc<Shared>);

impl TranscribeTool {
    async fn run(&self, input: &Value, cx: &ToolCtx) -> ToolDone {
        let Some(listener) = &self.0.listener else {
            return failed(SenseError::new(
                errors::SENSES_UNAVAILABLE,
                "Nothing can hear here.",
            ));
        };
        let (file, _) = match self.0.files.resolve(cx, text_field(input, "path")).await {
            Ok(found) => found,
            Err(done) => return done,
        };
        if listener.busy().is_some() {
            let why = "The speech worker is busy with a capture. Try again when it ends.";
            return failed(SenseError::new(errors::SPEECH_BUSY, why));
        }
        let roles = listener.roles();
        let chosen = choose_role(None, Need::File, &default_order(Need::File), &roles);
        let state = chosen.and_then(|c| {
            let info = roles
                .iter()
                .find(|r| r.role == c.role)
                .expect("a chosen role");
            may_start(&info.state)
                .map_err(|code| SenseError::new(code, "The speech model cannot start."))
        });
        if let Err(e) = state {
            return failed(e);
        }
        let (start_s, limit_s) = range(input);
        let ask = FileAsk {
            session: cx.session.clone(),
            call: cx.call.clone(),
            path: file.path,
            start_s,
            limit_s,
        };
        let stops = &self.0.stops;
        stops.begin(&cx.session, &cx.call);
        let mut job = listener.transcribe_file(&ask);
        let mut cancel: Option<BoxFuture<'_, ()>> = None;
        let heard = poll_fn(|w| {
            if let Poll::Ready(r) = job.as_mut().poll(w) {
                return Poll::Ready(Some(r));
            }
            if cancel.is_none() && stops.stopped(&cx.session, &cx.call, w.waker()) {
                cancel = Some(listener.cancel_file(&cx.session, &cx.call));
            }
            match cancel.as_mut().map(|c| c.as_mut().poll(w)) {
                Some(Poll::Ready(())) => Poll::Ready(None),
                _ => Poll::Pending,
            }
        })
        .await;
        stops.end(&cx.session, &cx.call);
        let text = match heard {
            None => return ToolDone::cancelled(),
            Some(Err(e)) => return failed(e),
            Some(Ok(t)) => t,
        };
        let mut done = ToolDone::ok(transcript_text(&text));
        let language = text.language.clone().map_or(Value::Null, Value::from);
        done.meta = Some(Value::object([
            ("from_s", Value::from(u64::from(text.from_s))),
            ("to_s", Value::from(u64::from(text.to_s))),
            ("total_s", Value::from(u64::from(text.total_s))),
            ("language", language),
        ]));
        done
    }
}

impl Tool for TranscribeTool {
    fn spec(&self) -> ToolSpec {
        SPEECH_SPECS[0].tool_spec()
    }

    fn kit(&self) -> Option<KitMember> {
        Some(SPEECH_SPECS[0].member())
    }

    /// The whole text stays readable when the shared limit cuts it.
    fn keeps(&self) -> bool {
        true
    }

    fn subjects(&self, input: &Value, _: &ToolCtx) -> Subjects {
        Subjects::Listed(vec![text_field(input, "path").trim().to_string()])
    }

    fn access<'a>(
        &'a self,
        input: &'a Value,
        cx: &'a ToolCtx,
    ) -> Option<BoxFuture<'a, Result<Access, ToolDone>>> {
        Some(Box::pin(async move {
            let (_, mut access) = self.0.files.resolve(cx, text_field(input, "path")).await?;
            let (start, limit) = range(input);
            let to = secs(start.saturating_add(limit));
            access.preview.push(PreviewItem::new(
                "Range",
                &format!("{} to {to}", secs(start)),
            ));
            Ok(access)
        }))
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move { ToolOutput::Done(self.run(input, cx).await) })
    }
}

/// `speak`.
pub(super) struct SpeakTool(pub(super) Arc<Shared>);

/// The text a call says, reduced, or why it cannot be said.
fn said(input: &Value) -> Result<String, SenseError> {
    let given = text_field(input, "text");
    if given.chars().count() > SPEAK_MAX {
        let why = "That is more than 2,000 characters to say at once.";
        return Err(SenseError::new(errors::SPEECH_TOO_LONG, why));
    }
    let text = speech_text(given);
    if !text.chars().any(char::is_alphanumeric) {
        return Err(SenseError::new(
            errors::SPEECH_EMPTY,
            "There is nothing to say.",
        ));
    }
    Ok(text)
}

impl SpeakTool {
    async fn run(&self, input: &Value, cx: &ToolCtx) -> Result<ToolDone, SenseError> {
        let Some(speaker) = &self.0.speaker else {
            return Err(SenseError::new(
                errors::SENSES_UNAVAILABLE,
                "Nothing can speak here.",
            ));
        };
        let text = said(input)?;
        if self.0.listener.as_ref().is_some_and(|l| l.busy().is_some()) {
            let why = "The microphone is listening, so nothing is said aloud now.";
            return Err(SenseError::new(errors::SPEECH_CAPTURING, why));
        }
        let (voice, rate) = self.0.voice(&cx.app);
        let spec = SpeakSpec {
            session: cx.session.clone(),
            utterance: cx.call.as_str().to_string(),
            text,
            voice,
            rate,
        };
        let spec = validate(spec, &speaker.voices().await)?;
        drop(speaker.speak(&spec).await?);
        let chars = spec.text.chars().count();
        let ms = speech_estimate_ms(&spec.text);
        let about = ((ms + 500) / 1_000).max(1);
        let mut done = ToolDone::ok(format!("speaking: {chars} characters, about {about} s"));
        done.meta = Some(Value::object([
            ("chars", Value::from(chars as u64)),
            ("ms", Value::from(ms)),
            ("utterance", Value::from(spec.utterance)),
        ]));
        Ok(done)
    }
}

impl Tool for SpeakTool {
    fn spec(&self) -> ToolSpec {
        SPEECH_SPECS[1].tool_spec()
    }

    fn kit(&self) -> Option<KitMember> {
        Some(SPEECH_SPECS[1].member())
    }

    fn access<'a>(
        &'a self,
        input: &'a Value,
        _: &'a ToolCtx,
    ) -> Option<BoxFuture<'a, Result<Access, ToolDone>>> {
        Some(Box::pin(async move {
            let text = said(input).map_err(failed)?;
            Ok(Access {
                sensitive: false,
                scope: Scope {
                    kind: ScopeKind::Audio,
                    id: SPEAKER.into(),
                    label: "This computer's speakers".into(),
                },
                preview: vec![PreviewItem::new("Text", &text)],
                reversible: false,
                remember: Remember::Session,
                confined: false,
                effects: None,
                also: Vec::new(),
                adds: Vec::new(),
            })
        }))
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let done = self.run(input, cx).await.unwrap_or_else(failed);
            ToolOutput::Done(done)
        })
    }
}

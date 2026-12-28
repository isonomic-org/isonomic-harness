// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `notify`: a notification on this device when the person is away from
//! the window. One a turn and six in any hour, per session. The text stays
//! on the device; only the tool call itself is logged.

pub mod contract;
mod fake;

use crate::engine;
use harness_core::future::BoxFuture;
use harness_core::kits::notify_errors as code;
use harness_core::safe::one_line;
use harness_core::*;
use harness_tools::{Kit, Tool, ToolCtx, ToolDone, ToolOutput};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

pub use fake::FakeNotifier;

/// What became of a post.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Posted {
    /// The notification was shown.
    Shown,
    /// The window is in front: nothing was shown.
    Focused,
    /// The person turned notifications off for the app.
    Off,
}

/// Posts a notification on this device. The window implements it.
pub trait Notifier: Send + Sync {
    /// Show `title` and `body` for a session of `app`.
    fn post(
        &self,
        app: &AppId,
        session: &SessionId,
        title: &str,
        body: &str,
    ) -> BoxFuture<'_, Posted>;
    /// Whether the person left notifications on for the app.
    fn enabled(&self, app: &AppId) -> bool;
}

/// Takes an hour may hold.
const AN_HOUR: usize = 6;
const HOUR_MS: Millis = 3_600_000;
/// The longest text and title, in characters.
const TEXT_MAX: usize = 200;
const TITLE_MAX: usize = 60;

/// One a turn, six in any 60 minutes, per session.
#[derive(Clone, Debug, Default)]
pub struct Allowance {
    last_turn: Option<TurnId>,
    times: VecDeque<Millis>,
}

impl Allowance {
    /// Why a notification in `turn` at `at` is refused, if it is.
    fn refusal(&mut self, turn: &TurnId, at: Millis) -> Option<&'static str> {
        while self.times.front().is_some_and(|t| *t + HOUR_MS <= at) {
            self.times.pop_front();
        }
        if self.last_turn.as_ref() == Some(turn) {
            return Some("already notified this turn");
        }
        (self.times.len() >= AN_HOUR).then_some("limit of 6 an hour reached")
    }

    /// Whether a notification may go now; a yes is recorded.
    pub fn take(&mut self, turn: &TurnId, at: Millis) -> bool {
        if self.refusal(turn, at).is_some() {
            return false;
        }
        self.last_turn = Some(turn.clone());
        self.times.push_back(at);
        true
    }
}

/// `notify`.
pub struct NotifyTool {
    notifier: Arc<dyn Notifier>,
    allowances: Mutex<HashMap<SessionId, Allowance>>,
}

impl NotifyTool {
    /// The tool over the device's notifier.
    pub fn new(notifier: Arc<dyn Notifier>) -> Self {
        Self {
            notifier,
            allowances: Mutex::default(),
        }
    }

    async fn run(&self, input: &Value, cx: &ToolCtx) -> ToolDone {
        let get = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("").trim();
        // A title is one plain line: no control or hidden characters.
        let title = one_line(get("title"), usize::MAX);
        let (text, title) = (get("text"), title.as_str());
        if text.is_empty() {
            return ToolDone::error(code::BLANK, "text is empty");
        }
        for (field, value, max) in [("text", text, TEXT_MAX), ("title", title, TITLE_MAX)] {
            let n = value.chars().count();
            if n > max {
                let m = format!("{field} is {n} characters; the limit is {max}");
                return ToolDone::error(code::TOO_LONG, &m);
            }
        }
        if !self.notifier.enabled(&cx.app) {
            return ToolDone::ok(OFF);
        }
        let turn = cx
            .turn
            .clone()
            .unwrap_or_else(|| TurnId::from(cx.call.as_str()));
        {
            let mut all = self.allowances.lock().unwrap_or_else(|e| e.into_inner());
            let a = all.entry(cx.session.clone()).or_default();
            if let Some(why) = a.refusal(&turn, cx.now) {
                return ToolDone::error(code::TOO_OFTEN, why);
            }
            a.take(&turn, cx.now);
        }
        let title = match title {
            "" => cx.app.as_str(),
            t => t,
        };
        match self.notifier.post(&cx.app, &cx.session, title, text).await {
            Posted::Shown => ToolDone::ok("Shown"),
            Posted::Focused => ToolDone::ok("Not needed: the window is in front"),
            Posted::Off => ToolDone::ok(OFF),
        }
    }
}

const OFF: &str = "Off: notifications are turned off for this app";

/// The `notify` tool as a kit of the host: offered to sessions a person
/// works in, never to a helper or a session a wake started (KIT-20 rule
/// 6). A purged session's allowance is let go.
pub struct NotifyKit {
    tool: Arc<NotifyTool>,
}

impl NotifyKit {
    /// The kit over the device's notifier.
    pub fn new(notifier: Arc<dyn Notifier>) -> Arc<Self> {
        Arc::new(Self {
            tool: Arc::new(NotifyTool::new(notifier)),
        })
    }
}

impl Kit for NotifyKit {
    fn name(&self) -> &'static str {
        "notify"
    }

    fn tools(&self, _: &AppId, _: &SessionId, class: &SessionClass) -> Vec<Arc<dyn Tool>> {
        match class {
            SessionClass::Interactive => vec![self.tool.clone()],
            _ => Vec::new(),
        }
    }

    /// The allowances are in memory only: [`Kit::drop_sessions`].
    fn forget<'a>(&'a self, _: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>> {
        harness_core::future::ready(Ok(()))
    }

    fn drop_sessions(&self, sessions: &[SessionId]) {
        let mut all = self
            .tool
            .allowances
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        sessions.iter().for_each(|s| drop(all.remove(s)));
    }
}

impl Tool for NotifyTool {
    fn spec(&self) -> ToolSpec {
        let field = |d: &str| {
            Value::object([
                ("type", Value::from("string")),
                ("description", Value::from(d)),
            ])
        };
        let input = Value::object([
            ("type", Value::from("object")),
            (
                "properties",
                Value::object([
                    ("text", field("The message, 200 characters at most")),
                    ("title", field("A heading, 60 characters at most")),
                ]),
            ),
            ("required", Value::from(vec!["text"])),
        ]);
        engine(
            "notify",
            "Show a notification on this device when the person is away from the window, \
for example when long work is done.",
            input,
        )
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move { ToolOutput::Done(self.run(input, cx).await) })
    }
}

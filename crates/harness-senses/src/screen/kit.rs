// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`ComputerKit`]: nine tools over one [`Desktop`], and what the kit
//! keeps per session between calls and turns.

use super::state::Desks;
use super::tools::ScreenTool;
use super::{Desktop, Front, Permit};
use crate::watch::RecallGate;
use crate::SenseResult;
use harness_core::future::BoxFuture;
use harness_core::kits::computer_errors::INTERRUPTED;
use harness_core::kits::SCREEN_NAMES;
use harness_core::*;
use harness_tools::{Kit, ResultStore, Tool};
use std::any::Any;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Engine settings of the computer kit. Not preset keys: a kit is opened
/// without a preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComputerSettings {
    /// Whether an action may bring an app to the front. Default `Ask`.
    pub front: Front,
    /// Offer `clipboard_read`. Default false.
    pub clipboard_read: bool,
    /// Actions per turn, steps of a batch counted singly. Default 30.
    pub max_actions: u32,
    /// Pictures kept per session. Default 20.
    pub max_pictures: usize,
}

impl Default for ComputerSettings {
    fn default() -> Self {
        ComputerSettings {
            front: Front::Ask,
            clipboard_read: false,
            max_actions: 30,
            max_pictures: 20,
        }
    }
}

/// What the kit's tools share.
pub(crate) struct Core {
    pub desktop: Arc<dyn Desktop>,
    pub results: Arc<dyn ResultStore>,
    pub settings: ComputerSettings,
    pub desks: Desks,
    /// Who says whether a session's ring may be read; with none, the
    /// desktop alone does.
    pub gate: Mutex<Option<Arc<dyn RecallGate>>>,
}

impl Core {
    /// Whether `screen_read {ago}` may read the session's ring.
    pub(crate) async fn may_recall(&self, s: &SessionId) -> bool {
        let gate = self.gate.lock().unwrap_or_else(|e| e.into_inner()).clone();
        match gate {
            None => true,
            Some(gate) => gate.allows(s).await,
        }
    }
}

/// The computer kit: nine tools over one `Desktop`.
pub struct ComputerKit {
    core: Arc<Core>,
    revision: AtomicU64,
}

impl ComputerKit {
    /// A kit over `desktop`. Cut results are kept in `results`.
    pub fn new(
        desktop: Arc<dyn Desktop>,
        results: Arc<dyn ResultStore>,
        settings: ComputerSettings,
    ) -> Arc<Self> {
        let core = Core {
            desktop,
            results,
            settings,
            desks: Desks::default(),
            gate: Mutex::default(),
        };
        Arc::new(ComputerKit {
            core: Arc::new(core),
            revision: AtomicU64::new(0),
        })
    }

    /// The desktop the kit's tools use.
    pub fn desktop(&self) -> &Arc<dyn Desktop> {
        &self.core.desktop
    }

    /// From now on `screen_read {ago}` reads a session's ring only when
    /// `gate` allows it: the host that starts the watches sets it.
    pub fn gate_recall(&self, gate: Arc<dyn RecallGate>) {
        *self.core.gate.lock().unwrap_or_else(|e| e.into_inner()) = Some(gate);
    }

    /// The helper reported a permission change, started or died: the next
    /// turn is offered the tools again from `Desktop::status`.
    pub fn changed(&self) {
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    /// Put the clipboard back as it was before the session's first
    /// `clipboard_write`. For the window's "Restore" button; not a tool.
    pub fn restore_clipboard<'a>(&'a self, s: &'a SessionId) -> BoxFuture<'a, SenseResult<bool>> {
        self.core.desktop.clip_restore(s)
    }

    /// The pictures a session holds, oldest first.
    pub fn pictures(&self, s: &SessionId) -> Vec<BlobId> {
        self.core.desks.with(s, |d| d.blobs())
    }
}

/// Which of the nine a session is offered (rule 2.2).
fn offered(core: &Core, class: &SessionClass) -> Vec<&'static str> {
    let st = core.desktop.status();
    let all = [st.accessibility, st.screen_recording, st.post_events];
    if all.iter().all(|p| *p == Permit::Unknown) {
        return Vec::new();
    }
    let reads = st.accessibility == Permit::Granted || st.screen_recording == Permit::Granted;
    let acts = reads && st.accessibility == Permit::Granted && *class == SessionClass::Interactive;
    let host = core.desktop.backend() == "host";
    let keep = |name: &&str| match *name {
        "screen_act" | "screen_steps" | "clipboard_write" => acts,
        "screen_point" => reads && host,
        "clipboard_read" => reads && core.settings.clipboard_read,
        _ => reads,
    };
    SCREEN_NAMES.iter().copied().filter(keep).collect()
}

/// The turn's count, latch and next picture number, from the log (rule 28.6).
fn rebuilt(log: &[SessionEvent]) -> (u32, bool, u32) {
    let mut tools: HashMap<&CallId, &str> = HashMap::new();
    let (mut actions, mut latched, mut highest) = (0, false, 0);
    for e in log {
        match &e.event {
            Event::User(_) => (actions, latched) = (0, false),
            Event::ToolCall(c) => {
                tools.insert(&c.call, c.tool.as_str());
            }
            Event::ToolResult(r) => {
                let picture = r.meta_str("picture").and_then(|p| p.strip_prefix('p'));
                highest = highest.max(picture.and_then(|n| n.parse().ok()).unwrap_or(0));
                let tool = tools.get(&r.call).copied().unwrap_or("");
                if !matches!(tool, "screen_act" | "screen_steps") {
                    continue;
                }
                let ran = r.meta.as_ref().and_then(|m| m.get("ran"));
                let ran = match ran {
                    Some(Value::Number(Number::Unsigned(n))) => *n as u32,
                    _ if tool == "screen_act" && r.meta_str("route").is_some() => 1,
                    _ => 0,
                };
                actions += ran;
                let code = r.error.as_ref().map(|e| e.code.as_str());
                latched |= code.or(r.meta_str("failed_code")) == Some(INTERRUPTED);
            }
            _ => {}
        }
    }
    (actions, latched, highest + 1)
}

impl Kit for ComputerKit {
    fn name(&self) -> &'static str {
        "computer"
    }

    fn tools(
        &self,
        _app: &AppId,
        _session: &SessionId,
        class: &SessionClass,
    ) -> Vec<Arc<dyn Tool>> {
        let tool = |name| Arc::new(ScreenTool::new(name, self.core.clone())) as Arc<dyn Tool>;
        offered(&self.core, class).into_iter().map(tool).collect()
    }

    fn open(&self, session: &SessionId, _from: Option<&SessionId>, log: &[SessionEvent]) {
        let (actions, latched, next_shot) = rebuilt(log);
        self.core.desks.with(session, |d| {
            d.actions = actions;
            d.latched = latched;
            d.next_shot = d.next_shot.max(next_shot);
        });
    }

    fn stop(&self, session: &SessionId, call: &CallId) {
        self.core.desktop.cancel(session, call);
        self.core.desks.with(session, |d| d.kept.remove(call));
    }

    /// A stopped wait or action ends by itself: an action after its
    /// current event (rule 28.7).
    fn stops_calls(&self) -> bool {
        true
    }

    fn end<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        for s in sessions {
            self.core.desks.with(s, |d| {
                let shots = std::mem::take(&mut d.shots);
                let next = d.next_shot;
                *d = Default::default();
                (d.shots, d.next_shot) = (shots, next);
            });
        }
        harness_core::future::ready(())
    }

    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let desks = self.core.desks.remove(sessions);
            for (s, d) in &desks {
                self.core.desktop.discard(s, &d.blobs()).await;
            }
            self.core.desktop.forget(sessions).await;
            Ok(())
        })
    }

    fn drop_sessions(&self, sessions: &[SessionId]) {
        self.core.desks.remove(sessions);
    }

    fn heard(&self, session: &SessionId, _content: &[Block]) {
        self.core.desks.with(session, |d| {
            d.actions = 0;
            d.points = 0;
            d.latched = false;
            d.last_acted = None;
        });
    }

    fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }
}

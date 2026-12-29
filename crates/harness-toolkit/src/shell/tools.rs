// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The four shell tools over an [`ExecBackend`](super::ExecBackend).
//! `access` works out where a command starts, what it may reach and what
//! the approval shows, and keeps that for the session's call; the run
//! uses what was kept. A command or a text that cannot be shown whole to
//! the person is refused before any approval. Every result fits the
//! session's cap.

use super::danger::{read_whole, simple_commands, warning, UNREAD};
use super::hidden::{first_hidden, refusal};
use super::keys::Key;
use super::kit::Shared;
use super::{Confinement, Enforcement, ExecError, Stdin};
use crate::files::{resolve, Linked, Place};
use harness_core::access::{Access, PreviewItem, Scope, Subjects};
use harness_core::kits::KitSpec;
use harness_core::offer::KitMember;
use harness_core::shell::{errors as code, COMMAND_MAX, READ_WAIT_MAX, WAIT_DEFAULT, WAIT_MAX};
use harness_core::{future::BoxFuture, AppId, CallId, Effect, Number, Remember};
use harness_core::{ScopeKind, SessionId, Value};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;
use std::task::Waker;

/// The default result cap, in bytes, when the capability table gives none.
pub const DEFAULT_CAP: usize = 8 * 1024;
/// The smallest cap the tools work to; a smaller one is raised to it.
pub const MIN_CAP: usize = 1024;
/// Resolved calls kept at most for one session; its oldest goes first.
const KEPT: usize = 64;
/// Resolved calls kept at most over all sessions.
const KEPT_IN_ALL: usize = 4096;
/// The most of a command a result's meta shows.
const SHOWN: usize = 160;

mod card;
mod process;
mod reply;
mod run;
mod write;

pub(super) type CallKey = (SessionId, CallId);

/// What `access` kept for a call's run.
pub(super) enum Plan {
    Run {
        place: Place,
        wait: u64,
        confinement: Confinement,
        input: Stdin,
    },
    Process {
        id: String,
        scope: String,
        wait: u64,
        /// It had ended when the call was resolved.
        ended: bool,
        /// It has a terminal.
        terminal: bool,
    },
    Write {
        id: String,
        scope: String,
        text: String,
        key: Key,
        terminal: bool,
    },
}

/// A resolved call, kept for its run.
pub(super) struct Kept {
    pub(super) key: CallKey,
    app: AppId,
    plan: Option<Plan>,
    /// A stop was asked for.
    pub(super) stop: bool,
    /// The run, to wake when a stop is asked for.
    pub(super) waker: Option<Waker>,
}

/// One shell tool.
pub struct ShellTool {
    spec: &'static KitSpec,
    kit: Arc<Shared>,
}

/// The shell kit's tools over `backend`, in the specs' order.
#[deprecated(note = "use ShellKit::new(backend, grants).shell_tools()")]
pub fn shell_kit(
    backend: Arc<dyn super::ExecBackend>,
    grants: Arc<dyn crate::Grants>,
) -> Vec<Arc<ShellTool>> {
    super::ShellKit::new(backend, grants).shell_tools()
}

pub(super) fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    input.get(key).and_then(Value::as_str).unwrap_or("")
}

pub(super) fn item(label: &str, value: impl Into<String>) -> PreviewItem {
    PreviewItem {
        label: label.into(),
        value: value.into(),
    }
}

pub(super) fn fail(e: ExecError) -> ToolDone {
    ToolDone::error(e.code, &e.message)
}

pub(super) fn shown(s: &str) -> String {
    if s.chars().count() <= SHOWN {
        return s.to_owned();
    }
    let cut: String = s.chars().take(SHOWN - 3).collect();
    format!("{cut}...")
}

fn seconds(input: &Value, max: u64, absent: u64) -> Result<u64, ExecError> {
    match input.get("wait_seconds") {
        None | Some(Value::Null) => Ok(absent),
        Some(Value::Number(Number::Unsigned(n))) => Ok((*n).min(max)),
        Some(_) => Err(ExecError::new(
            "tool.input",
            format!("wait_seconds is a whole number of seconds, 0 to {max}."),
        )),
    }
}

/// The fields of `input` that `schema` does not list.
fn unknown_fields<'a>(input: &'a Value, schema: &Value) -> Vec<&'a str> {
    let (Value::Object(given), Some(Value::Object(known))) = (input, schema.get("properties"))
    else {
        return Vec::new();
    };
    let keys = given.keys().map(String::as_str);
    keys.filter(|k| !known.contains_key(*k)).collect()
}

/// The wait of `run_command`, in seconds: 10 when absent, 0 to 120,
/// larger brought to 120; a negative or a non-integer is `tool.input`.
pub fn wait_seconds(input: &Value) -> Result<u64, ExecError> {
    seconds(input, WAIT_MAX, WAIT_DEFAULT)
}

/// The wait of `process_read`, in seconds: 0 when absent, 0 to 60,
/// larger brought to 60.
pub fn read_wait(input: &Value) -> Result<u64, ExecError> {
    seconds(input, READ_WAIT_MAX, 0)
}

/// The command's or the text's length and hidden characters.
pub(super) fn shown_whole(field: &str, value: &str) -> Result<(), ExecError> {
    let length = value.chars().count();
    if length > COMMAND_MAX {
        let more = if field == "command" {
            " Write it to a script file and run that."
        } else {
            ""
        };
        return Err(ExecError::new(
            code::TOO_LONG,
            format!("The {field} is {length} characters and the limit is {COMMAND_MAX}.{more}"),
        ));
    }
    match first_hidden(value) {
        Some((at, c)) => Err(ExecError::new("tool.input", refusal(field, at, c))),
        None => Ok(()),
    }
}

/// Removes a call's kept entry when its run ends or is given up, and asks
/// the backend to stop a command that was given up while it ran.
pub(super) struct Guard<'a> {
    pub(super) kit: &'a Shared,
    pub(super) key: CallKey,
    pub(super) running: bool,
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.kit.kept().retain(|k| k.key != self.key);
        if self.running {
            self.kit.backend.cancel(&self.key.0, &self.key.1);
        }
    }
}

impl Shared {
    pub(super) fn keep(&self, cx: &ToolCtx, plan: Plan) {
        let key = (cx.session.clone(), cx.call.clone());
        let mut kept = self.kept();
        kept.retain(|k| k.key != key);
        let mine = kept.iter().filter(|k| k.key.0 == key.0).count();
        if mine >= KEPT {
            if let Some(i) = kept.iter().position(|k| k.key.0 == key.0) {
                kept.remove(i);
            }
        }
        if kept.len() >= KEPT_IN_ALL {
            kept.pop_front();
        }
        kept.push_back(Kept {
            key,
            app: cx.app.clone(),
            plan: Some(plan),
            stop: false,
            waker: None,
        });
    }

    /// The folders the session's grants name, each once: read only unless
    /// a grant lets the app change it.
    pub(super) fn folders(&self, cx: &ToolCtx) -> Vec<Linked> {
        let held = self.grants.held(&cx.app, &cx.session);
        let mut out: Vec<Linked> = Vec::new();
        for h in &held {
            if h.scope.kind != ScopeKind::Folder || h.scope.id == "*" {
                continue;
            }
            let writes = h.effect == Effect::ModifiesData;
            match out.iter_mut().find(|l| l.id == h.scope.id) {
                Some(l) => l.read_only &= !writes,
                None => out.push(Linked {
                    id: h.scope.id.clone(),
                    label: h.scope.label.clone(),
                    read_only: !writes,
                }),
            }
        }
        out
    }

    fn network(&self, cx: &ToolCtx) -> bool {
        let held = self.grants.held(&cx.app, &cx.session);
        held.iter().any(|h| h.scope.kind == ScopeKind::Web)
    }

    fn confinement(&self, cx: &ToolCtx) -> Confinement {
        let writable = self.folders(cx).into_iter().filter(|l| !l.read_only);
        let writable = writable.map(|l| l.id).collect();
        super::confine(&*self.backend, writable, self.network(cx))
    }

    /// The access of a call that can run anything: never remembered,
    /// never undone, and without its outward effect when a confined
    /// command has no network.
    pub(super) fn execute(
        &self,
        spec: &KitSpec,
        cx: &ToolCtx,
        scope: Scope,
        preview: Vec<PreviewItem>,
    ) -> Access {
        let confined = self.backend.enforcement() == Enforcement::Full;
        let effects = (confined && !self.network(cx)).then(|| {
            let all = spec.effects.iter();
            all.filter(|e| **e != Effect::ActsOutward)
                .cloned()
                .collect()
        });
        Access {
            sensitive: false,
            scope,
            preview,
            reversible: false,
            remember: Remember::Once,
            confined,
            effects,
            also: Vec::new(),
            adds: Vec::new(),
        }
    }

    /// A stop request for a call: a command it is waiting on is ended, and
    /// one it has not started yet never starts. A call the kit does not
    /// know is left alone.
    fn cancel(&self, session: &SessionId, call: &CallId) {
        let mut kept = self.kept();
        let Some(k) = kept
            .iter_mut()
            .find(|k| &k.key.0 == session && &k.key.1 == call)
        else {
            return;
        };
        k.stop = true;
        let waker = k.waker.take();
        drop(kept);
        self.backend.cancel(session, call);
        if let Some(w) = waker {
            w.wake();
        }
    }
}

impl ShellTool {
    pub(super) fn new(spec: &'static KitSpec, kit: Arc<Shared>) -> Arc<Self> {
        Arc::new(Self { spec, kit })
    }

    pub(super) fn name(&self) -> &'static str {
        self.spec.name
    }

    pub(super) fn cap(cx: &ToolCtx) -> usize {
        cx.result_cap.unwrap_or(DEFAULT_CAP).max(MIN_CAP)
    }

    /// A stop request for a call of this session, from the host when the
    /// call is cancelled.
    pub fn cancel(&self, session: &SessionId, call: &CallId) {
        self.kit.cancel(session, call);
    }

    /// As a tool to register.
    pub fn tool(self: &Arc<Self>) -> Arc<dyn Tool> {
        self.clone()
    }

    fn resolve_run(&self, input: &Value, cx: &ToolCtx) -> Result<Access, ExecError> {
        let kit = &self.kit;
        let command = text(input, "command");
        if command.trim().is_empty() {
            return Err(ExecError::new("tool.input", "run_command needs a command."));
        }
        shown_whole("command", command)?;
        let wait = wait_seconds(input)?;
        let stdin = match input.get("input") {
            None | Some(Value::Null) | Some(Value::Bool(false)) => Stdin::Closed,
            Some(Value::Bool(true)) => Stdin::Terminal,
            Some(_) => return Err(ExecError::new("tool.input", "input is true or false.")),
        };
        let path = text(input, "path");
        let place = resolve(&cx.app, &kit.folders(cx), path)
            .map_err(|e| ExecError::new(e.code, e.message))?;
        // A path the files kit refuses keeps its code; one it takes may
        // still hold a mark that changes how the folder is shown.
        if let Some((at, c)) = first_hidden(path) {
            return Err(ExecError::new("tool.input", refusal("path", at, c)));
        }
        if let Some(floor) = super::floor::check(command) {
            return Err(ExecError::new(code::FORBIDDEN, floor.refusal()));
        }
        let confinement = kit.confinement(cx);
        let mut preview = vec![item("Command", command), item("Folder", place.logical())];
        if wait == 0 {
            preview.push(item("Keeps running", "Stays on after it starts"));
        }
        if stdin == Stdin::Terminal {
            preview.push(item(
                "Takes input",
                "The assistant can type into it later, asking each time",
            ));
        }
        if let Some(w) = warning(command) {
            preview.push(item("Warning", w));
        }
        if !read_whole(command) {
            preview.push(PreviewItem::warning(UNREAD));
        }
        let scope = Scope {
            kind: ScopeKind::Folder,
            id: place.folder.clone(),
            label: place.label.clone(),
        };
        let access = kit.execute(self.spec, cx, scope, preview);
        let plan = Plan::Run {
            place,
            wait,
            confinement,
            input: stdin,
        };
        kit.keep(cx, plan);
        Ok(access)
    }
}

impl Tool for ShellTool {
    fn spec(&self) -> harness_core::ToolSpec {
        self.spec.tool_spec()
    }

    fn kit(&self) -> Option<KitMember> {
        Some(self.spec.member())
    }

    /// For `run_command`, each simple command it would run
    /// ([`simple_commands`]), and for `process_write` each of its text; a
    /// command that could not be read whole is unreadable. Reading and
    /// stopping touch nothing a rule names.
    fn subjects(&self, input: &Value, _cx: &ToolCtx) -> Subjects {
        let field = match self.name() {
            "run_command" => "command",
            "process_write" => "text",
            _ => return Subjects::Listed(Vec::new()),
        };
        let line = text(input, field);
        if line.is_empty() {
            return Subjects::Listed(Vec::new());
        }
        match simple_commands(line) {
            Some(commands) => Subjects::Listed(commands),
            None => Subjects::Unreadable,
        }
    }

    fn access<'a>(
        &'a self,
        input: &'a Value,
        cx: &'a ToolCtx,
    ) -> Option<BoxFuture<'a, Result<Access, ToolDone>>> {
        Some(Box::pin(async move {
            let unknown = unknown_fields(input, &self.spec().input_schema);
            if !unknown.is_empty() {
                let s = if unknown.len() == 1 { "" } else { "s" };
                let m = format!("{} takes no field{s} {}.", self.name(), unknown.join(", "));
                return Err(fail(ExecError::new("tool.input", m)));
            }
            let access = match self.name() {
                "run_command" => self.resolve_run(input, cx),
                "process_write" => self.resolve_write(input, cx),
                _ => self.resolve_process(input, cx),
            };
            access.map_err(fail)
        }))
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let key = (cx.session.clone(), cx.call.clone());
            // The entry stays while the call runs, so a stop finds it.
            let taken = {
                let mut kept = self.kit.kept();
                let k = kept.iter_mut().find(|k| k.key == key);
                k.map(|k| (k.plan.take(), k.app.clone(), k.stop))
            };
            let Some((Some(plan), app, stop)) = taken else {
                return ToolOutput::Done(ToolDone::error(
                    "tool.unresolved",
                    "The call ran without its access check.",
                ));
            };
            let mut guard = Guard {
                kit: &self.kit,
                key,
                running: false,
            };
            if app != cx.app {
                return ToolOutput::Done(ToolDone::error(
                    "tool.unresolved",
                    "The call was resolved for another app.",
                ));
            }
            if stop {
                return ToolOutput::Done(ToolDone::cancelled());
            }
            let done = match plan {
                Plan::Run { .. } => self.run(input, cx, plan, &mut guard).await,
                Plan::Process { .. } => self.process(cx, plan, &mut guard).await,
                Plan::Write { .. } => self.send(cx, plan, &mut guard).await,
            };
            ToolOutput::Done(done)
        })
    }
}

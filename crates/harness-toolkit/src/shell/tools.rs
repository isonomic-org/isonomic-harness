// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The three shell tools over an [`ExecBackend`]. `access` works out
//! where a command starts, what it may reach and what the approval shows,
//! and keeps that for the session's call; the run uses what was kept. A
//! command that cannot be shown whole to the person is refused before any
//! approval. Every result fits the session's cap.

use super::danger::{read_whole, simple_commands, warning, UNREAD};
use super::hidden::{first_hidden, refusal};
use super::{Confinement, Enforcement, ExecBackend, ExecError};
use crate::files::{resolve, Linked, Place};
use crate::Grants;
use harness_core::access::{Access, PreviewItem, Scope, Subjects};
use harness_core::kits::KitSpec;
use harness_core::offer::KitMember;
use harness_core::shell::{errors as code, COMMAND_MAX, SHELL_SPECS, WAIT_DEFAULT, WAIT_MAX};
use harness_core::{future::BoxFuture, AppId, CallId, Effect, Number, Remember};
use harness_core::{ScopeKind, SessionId, Value};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::Waker;

/// The default result cap, in bytes, when the capability table gives none.
pub const DEFAULT_CAP: usize = 8 * 1024;
/// The smallest cap the tools work to; a smaller one is raised to it.
pub const MIN_CAP: usize = 1024;
/// Resolved calls kept at most for one session; its oldest goes first.
const KEPT: usize = 64;
/// Resolved calls kept at most over all sessions.
const KEPT_IN_ALL: usize = 4096;
/// The most of a command a result's first line or meta shows.
const SHOWN: usize = 160;

mod run;

type Key = (SessionId, CallId);

/// What `access` kept for a call's run.
enum Plan {
    Run {
        place: Place,
        wait: u64,
        confinement: Confinement,
    },
    Process {
        id: String,
        scope: String,
    },
}

struct Kept {
    key: Key,
    app: AppId,
    plan: Option<Plan>,
    /// A stop was asked for.
    stop: bool,
    /// The run, to wake when a stop is asked for.
    waker: Option<Waker>,
}

struct Kit {
    backend: Arc<dyn ExecBackend>,
    grants: Arc<dyn Grants>,
    calls: Mutex<VecDeque<Kept>>,
}

/// One shell tool.
pub struct ShellTool {
    spec: &'static KitSpec,
    kit: Arc<Kit>,
}

/// The shell kit over `backend`, in the specs' order. `grants` says which
/// folders a command may start in and write, and whether it may use the
/// network.
pub fn shell_kit(backend: Arc<dyn ExecBackend>, grants: Arc<dyn Grants>) -> Vec<Arc<ShellTool>> {
    let kit = Arc::new(Kit {
        backend,
        grants,
        calls: Mutex::new(VecDeque::new()),
    });
    SHELL_SPECS
        .iter()
        .map(|spec| {
            Arc::new(ShellTool {
                spec,
                kit: kit.clone(),
            })
        })
        .collect()
}

fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    input.get(key).and_then(Value::as_str).unwrap_or("")
}

fn item(label: &str, value: impl Into<String>) -> PreviewItem {
    PreviewItem {
        label: label.into(),
        value: value.into(),
    }
}

fn fail(e: ExecError) -> ToolDone {
    ToolDone::error(e.code, &e.message)
}

fn shown(s: &str) -> String {
    if s.chars().count() <= SHOWN {
        return s.to_owned();
    }
    let cut: String = s.chars().take(SHOWN - 3).collect();
    format!("{cut}...")
}

/// How long to wait, in seconds: the default when left out, and a number
/// outside the limits is brought to the nearest one.
pub(crate) fn wait_seconds(input: &Value) -> Result<u64, ExecError> {
    match input.get("wait_seconds") {
        None | Some(Value::Null) => Ok(WAIT_DEFAULT),
        Some(Value::Number(Number::Unsigned(n))) => Ok((*n).clamp(1, WAIT_MAX)),
        Some(Value::Number(Number::Signed(_))) => Ok(1),
        Some(_) => Err(ExecError::new(
            "tool.input",
            format!("wait_seconds is a whole number of seconds, 1 to {WAIT_MAX}."),
        )),
    }
}

/// Removes a call's kept entry when its run ends or is given up, and asks
/// the backend to stop a command that was given up while it ran.
struct Guard<'a> {
    kit: &'a Kit,
    key: Key,
    running: bool,
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.kit.kept().retain(|k| k.key != self.key);
        if self.running {
            self.kit.backend.cancel(&self.key.0, &self.key.1);
        }
    }
}

impl Kit {
    fn kept(&self) -> MutexGuard<'_, VecDeque<Kept>> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn keep(&self, cx: &ToolCtx, plan: Plan) {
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
    fn folders(&self, cx: &ToolCtx) -> Vec<Linked> {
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

    fn confinement(&self, cx: &ToolCtx) -> Confinement {
        let held = self.grants.held(&cx.app, &cx.session);
        let writable: Vec<String> = self
            .folders(cx)
            .into_iter()
            .filter(|l| !l.read_only)
            .map(|l| l.id)
            .collect();
        let network = held.iter().any(|h| h.scope.kind == ScopeKind::Web);
        super::confine(&*self.backend, writable, network)
    }

    /// The session's processes, for a result's meta.
    fn listed(&self, session: &SessionId) -> Value {
        let all = self.backend.processes(session);
        Value::Array(
            all.iter()
                .filter(|p| p.running)
                .map(|p| {
                    Value::object([
                        ("process", Value::from(p.id.as_str())),
                        ("command", Value::from(shown(&p.command))),
                    ])
                })
                .collect(),
        )
    }

    fn meta(&self, cx: &ToolCtx, scope: &str, more: Vec<(&'static str, Value)>) -> Value {
        let mut facts = vec![
            ("scope", Value::from(scope)),
            ("backend", Value::from(self.backend.name())),
        ];
        facts.extend(more);
        facts.push(("processes", self.listed(&cx.session)));
        Value::object(facts)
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
    fn name(&self) -> &'static str {
        self.spec.name
    }

    fn cap(cx: &ToolCtx) -> usize {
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
        let length = command.chars().count();
        if length > COMMAND_MAX {
            return Err(ExecError::new(
                code::TOO_LONG,
                format!(
                    "The command is {length} characters and the limit is {COMMAND_MAX}. Write it to a script file and run that."
                ),
            ));
        }
        if let Some((at, c)) = first_hidden(command) {
            return Err(ExecError::new("tool.input", refusal("command", at, c)));
        }
        if let Some(floor) = super::floor::check(command) {
            return Err(ExecError::new(code::FORBIDDEN, floor.refusal()));
        }
        let wait = wait_seconds(input)?;
        let path = text(input, "path");
        let place = resolve(&cx.app, &kit.folders(cx), path)
            .map_err(|e| ExecError::new(e.code, e.message))?;
        // A path the files kit refuses keeps its code; one it takes may
        // still hold a mark that changes how the folder is shown.
        if let Some((at, c)) = first_hidden(path) {
            return Err(ExecError::new("tool.input", refusal("path", at, c)));
        }
        let confinement = kit.confinement(cx);
        let mut preview = vec![item("Command", command), item("Folder", place.logical())];
        if let Some(w) = warning(command) {
            preview.push(item("Warning", w));
        }
        if !read_whole(command) {
            preview.push(PreviewItem::warning(UNREAD));
        }
        let confined = kit.backend.enforcement() == Enforcement::Full;
        // A confined command can only do what was mounted for it: with no
        // network it cannot act outward.
        let effects = (confined && !confinement.network).then(|| {
            let all = self.spec.effects.iter();
            all.filter(|e| **e != Effect::ActsOutward)
                .cloned()
                .collect()
        });
        let access = Access {
            scope: Scope {
                kind: ScopeKind::Folder,
                id: place.folder.clone(),
                label: place.label.clone(),
            },
            preview,
            reversible: false,
            remember: Remember::Once,
            confined,
            effects,
            also: Vec::new(),
        };
        let plan = Plan::Run {
            place,
            wait,
            confinement,
        };
        kit.keep(cx, plan);
        Ok(access)
    }

    fn resolve_process(&self, input: &Value, cx: &ToolCtx) -> Result<Access, ExecError> {
        let kit = &self.kit;
        let id = text(input, "process").trim();
        if id.is_empty() {
            let msg = format!("{} needs the process id run_command gave.", self.name());
            return Err(ExecError::new("tool.input", msg));
        }
        let all = kit.backend.processes(&cx.session);
        let Some(p) = all.iter().find(|p| p.id == id) else {
            let ids: Vec<&str> = all.iter().map(|p| p.id.as_str()).collect();
            let list = if ids.is_empty() {
                "No process is running in this chat.".to_owned()
            } else {
                format!("Running here: {}.", ids.join(", "))
            };
            return Err(ExecError::new(
                code::UNKNOWN_PROCESS,
                format!("There is no process {}. {list}", shown(id)),
            ));
        };
        let folders = kit.folders(cx);
        let label = folders.iter().find(|l| l.id == p.folder);
        let stops = self.name() == "process_stop";
        let access = Access {
            scope: Scope {
                kind: ScopeKind::Folder,
                id: p.folder.clone(),
                label: label.map_or(p.folder.clone(), |l| l.label.clone()),
            },
            preview: vec![item("Process", id), item("Command", p.command.as_str())],
            reversible: !stops,
            remember: Remember::Once,
            confined: kit.backend.confined(),
            effects: None,
            also: Vec::new(),
        };
        let plan = Plan::Process {
            id: id.to_owned(),
            scope: p.folder.clone(),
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
    /// ([`simple_commands`]); a command that could not be read whole is
    /// unreadable. The process tools touch nothing a rule names.
    fn subjects(&self, input: &Value, _cx: &ToolCtx) -> Subjects {
        if self.name() != "run_command" {
            return Subjects::Listed(Vec::new());
        }
        match simple_commands(text(input, "command")) {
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
            let access = if self.name() == "run_command" {
                self.resolve_run(input, cx)
            } else {
                self.resolve_process(input, cx)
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
            ToolOutput::Done(self.run(input, cx, plan, &mut guard).await)
        })
    }
}

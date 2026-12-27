// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `process_read` and `process_stop`: resolving a process id of the
//! session, reading it (and waiting for output), stopping it, and the
//! words for a process that is not there.

use super::super::{Ended, ExecError, Gone, Output, Progress, Wait};
use super::reply::{Facts, Reply};
use super::run::cleaned;
use super::{fail, item, read_wait, shown, text, Guard, Plan, ShellTool};
use harness_core::access::{Access, Scope};
use harness_core::process::EndReason;
use harness_core::shell::errors as code;
use harness_core::{future::BoxFuture, Remember, ScopeKind, Value};
use harness_tools::{ToolCtx, ToolDone};
use std::task::Poll;

impl ShellTool {
    /// `shell.unknown_process` in the kit's words: why it is gone when
    /// the kit knows, else what the session has running.
    pub(super) fn unknown(&self, cx: &ToolCtx, id: &str) -> ExecError {
        let message = match self.kit.gone(&cx.session, id) {
            Some(Gone::Restart) => format!("{id} ended when the app restarted."),
            Some(Gone::Person) => format!("The person stopped {id}."),
            Some(Gone::Expired) => format!("{id} ended and its result is no longer kept."),
            None => {
                let all = self.kit.backend.processes(&cx.session);
                let ids: Vec<&str> = all
                    .iter()
                    .filter(|p| p.running)
                    .map(|p| p.id.as_str())
                    .collect();
                let list = if ids.is_empty() {
                    "No process is running in this chat.".to_owned()
                } else {
                    format!("Running here: {}.", ids.join(", "))
                };
                format!("There is no process {}. {list}", shown(id))
            }
        };
        ExecError::new(code::UNKNOWN_PROCESS, message)
    }

    /// The process id a call names, and the session's process of that id.
    pub(super) fn named(
        &self,
        input: &Value,
        cx: &ToolCtx,
    ) -> Result<super::super::Process, ExecError> {
        let id = text(input, "process").trim();
        if id.is_empty() {
            let msg = format!("{} needs the process id run_command gave.", self.name());
            return Err(ExecError::new("tool.input", msg));
        }
        let all = self.kit.backend.processes(&cx.session);
        all.into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| self.unknown(cx, id))
    }

    /// The scope of a process: the folder it started in.
    pub(super) fn scope_of(&self, cx: &ToolCtx, folder: &str) -> Scope {
        let folders = self.kit.folders(cx);
        let label = folders.iter().find(|l| l.id == folder);
        Scope {
            kind: ScopeKind::Folder,
            id: folder.to_owned(),
            label: label.map_or(folder.to_owned(), |l| l.label.clone()),
        }
    }

    pub(super) fn resolve_process(&self, input: &Value, cx: &ToolCtx) -> Result<Access, ExecError> {
        let reads = self.name() == "process_read";
        if text(input, "process").trim().is_empty() {
            self.named(input, cx)?;
        }
        let wait = if reads { read_wait(input)? } else { 0 };
        let p = self.named(input, cx)?;
        let access = Access {
            sensitive: false,
            scope: self.scope_of(cx, &p.folder),
            preview: vec![
                item("Process", p.id.as_str()),
                item("Command", p.command.as_str()),
            ],
            reversible: reads,
            remember: Remember::Once,
            confined: self.kit.backend.confined(),
            effects: None,
            also: Vec::new(),
            adds: Vec::new(),
        };
        let plan = Plan::Process {
            id: p.id.clone(),
            scope: p.folder.clone(),
            wait,
            ended: !p.running,
            terminal: p.terminal,
        };
        self.kit.keep(cx, plan);
        Ok(access)
    }

    /// `f`, until it ends or a stop is asked for the call: `None` then,
    /// and what `f` would have given is not taken.
    pub(super) async fn unless_stopped<T>(
        &self,
        guard: &Guard<'_>,
        mut f: BoxFuture<'_, T>,
    ) -> Option<T> {
        let kit = &self.kit;
        std::future::poll_fn(|pcx| {
            {
                let mut kept = kit.kept();
                match kept.iter_mut().find(|k| k.key == guard.key) {
                    Some(k) if !k.stop => k.waker = Some(pcx.waker().clone()),
                    _ => return Poll::Ready(None),
                }
            }
            f.as_mut().poll(pcx).map(Some)
        })
        .await
    }

    /// The state line of a read, a write or a stop that found the end.
    pub(super) fn state_line(&self, cx: &ToolCtx, id: &str, p: &Progress) -> String {
        let Some(e) = &p.ended else {
            return if p.waiting {
                format!("Process {id} is waiting for input.")
            } else {
                format!("Process {id} is still running.")
            };
        };
        let person = self.kit.gone(&cx.session, id) == Some(Gone::Person);
        let limits = self.kit.backend.limits();
        match (&e.reason, e.code) {
            (EndReason::Exit, Some(c)) => format!("Process {id} ended with exit code {c}."),
            (EndReason::Life, _) => {
                format!(
                    "Process {id} was ended at its time limit ({} s).",
                    limits.life_s
                )
            }
            (EndReason::Silence, _) => format!(
                "Process {id} was ended after {} s with no output.",
                limits.silence_s
            ),
            (EndReason::Person, _) => format!("Process {id} was stopped by the person."),
            _ if person => format!("Process {id} was stopped by the person."),
            _ => format!("Process {id} was ended by a signal."),
        }
    }

    /// The output of a process, through its cleaner; the cleaner goes
    /// with the end.
    pub(super) fn clean_for(&self, cx: &ToolCtx, id: &str, output: Output, end: bool) -> Output {
        self.kit.session(&cx.session, |s| {
            let mut cleaner = s.cleaners.remove(id).unwrap_or_default();
            let out = cleaned(&mut cleaner, output, end);
            if end {
                s.finished.insert(id.to_owned());
                s.quiet.remove(id);
                s.waits.remove(id);
            } else {
                s.cleaners.insert(id.to_owned(), cleaner);
            }
            out
        })
    }

    pub(super) async fn process(
        &self,
        cx: &ToolCtx,
        plan: Plan,
        guard: &mut Guard<'_>,
    ) -> ToolDone {
        let Plan::Process {
            id,
            scope,
            wait,
            ended,
            terminal,
        } = plan
        else {
            unreachable!("a process call keeps a process plan")
        };
        let mut more: Facts = vec![("process", Value::from(id.as_str()))];
        if self.name() == "process_read" {
            more.push(("terminal", Value::Bool(terminal)));
        }
        let done = if self.name() == "process_stop" {
            self.stop(cx, &id, ended, &mut more).await
        } else {
            self.read(cx, &id, wait, guard, &mut more).await
        };
        let mut done = done;
        done.meta = Some(self.meta(cx, &scope, more));
        done
    }

    async fn read(
        &self,
        cx: &ToolCtx,
        id: &str,
        wait: u64,
        guard: &Guard<'_>,
        more: &mut Facts,
    ) -> ToolDone {
        let backend = &self.kit.backend;
        let read = if wait == 0 {
            backend.read(&cx.session, id)
        } else {
            let call = cx.call.clone();
            self.kit
                .session(&cx.session, |s| s.waits.insert(id.to_owned(), call));
            backend.read_within(&cx.session, id, Wait::First(wait * 1000))
        };
        let Some(read) = self.unless_stopped(guard, read).await else {
            self.kit.session(&cx.session, |s| s.waits.remove(id));
            return ToolDone::cancelled();
        };
        let p = match read {
            Ok(p) => p,
            Err(e) if e.code == code::UNKNOWN_PROCESS => return fail(self.unknown(cx, id)),
            Err(e) => return fail(e),
        };
        let first = self.state_line(cx, id, &p);
        let output = self.clean_for(cx, id, p.output.clone(), p.ended.is_some());
        let nothing = output.text.is_empty() && output.omitted == 0;
        let quiet = wait == 0 && nothing && p.ended.is_none();
        let again = self.kit.session(&cx.session, |s| {
            s.waits.remove(id);
            let again = quiet && s.quiet.contains(id);
            if quiet {
                s.quiet.insert(id.to_owned());
            } else {
                s.quiet.remove(id);
            }
            again
        });
        self.facts(&p, more);
        let mut trailers = Vec::new();
        if again {
            trailers.push("Nothing new. Use wait_seconds to wait for output.".to_owned());
        }
        let reply = Reply {
            first,
            label: "New output:",
            empty: "No new output.",
            output,
            trailers,
            exit: p.ended.as_ref().and_then(|e| e.code),
        };
        ToolDone::ok(self.reply(cx, reply, more).await)
    }

    /// The meta of a read or a write: the terminal, waiting and the end.
    pub(super) fn facts(&self, p: &Progress, more: &mut Facts) {
        more.push(("waiting", Value::Bool(p.waiting)));
        if p.ended.is_some() {
            more.push(("ended", Value::Bool(true)));
        }
    }

    async fn stop(&self, cx: &ToolCtx, id: &str, ended: bool, more: &mut Facts) -> ToolDone {
        let backend = &self.kit.backend;
        let got = if ended {
            backend
                .read(&cx.session, id)
                .await
                .map(|p| (p.output, p.ended))
        } else {
            backend.stop(&cx.session, id).await.map(|o| (o, None))
        };
        let (output, end) = match got {
            Ok(got) => got,
            Err(e) if e.code == code::UNKNOWN_PROCESS => return fail(self.unknown(cx, id)),
            Err(e) => return fail(e),
        };
        let first = match (ended, end.as_ref().and_then(|e: &Ended| e.code)) {
            (false, _) => format!("Stopped process {id}."),
            (true, Some(c)) => format!("Process {id} had already ended with exit code {c}."),
            (true, None) => format!("Process {id} had already ended."),
        };
        more.push(("ended", Value::Bool(true)));
        let reply = Reply {
            first,
            label: "Last output:",
            empty: "No new output.",
            output: self.clean_for(cx, id, output, true),
            trailers: Vec::new(),
            exit: None,
        };
        ToolDone::ok(self.reply(cx, reply, more).await)
    }
}

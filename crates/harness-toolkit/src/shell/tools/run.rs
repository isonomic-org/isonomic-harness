// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Running a resolved `run_command` call and shaping its result: one text
//! block for the model that fits the cap, and meta for the person's view.

use super::super::clean::Cleaner;
use super::super::env::command_env;
use super::super::{Command, ExecError, Output, Ran, Stdin};
use super::reply::{Facts, Reply};
use super::{fail, text, Guard, Plan, ShellTool};
use harness_core::shell::errors as code;
use harness_core::{Block, Value};
use harness_tools::{ToolCtx, ToolDone};
use std::task::Poll;

const NUMBERS: [&str; 9] = [
    "No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight",
];

/// The output, cleaned by `cleaner`.
pub(super) fn cleaned(cleaner: &mut Cleaner, output: Output, end: bool) -> Output {
    let mut text = cleaner.push(&output.text);
    if end {
        text.push_str(&cleaner.finish());
    }
    Output {
        text,
        omitted: output.omitted,
    }
}

impl ShellTool {
    /// `shell.too_many` in the kit's words: how many run, and which.
    fn too_many(&self, cx: &ToolCtx) -> ExecError {
        let all = self.kit.backend.processes(&cx.session);
        let ids: Vec<&str> = all
            .iter()
            .filter(|p| p.running)
            .map(|p| p.id.as_str())
            .collect();
        let word = NUMBERS.get(ids.len()).copied().unwrap_or("Many");
        ExecError::new(
            code::TOO_MANY,
            format!(
                "{word} commands are already running: {}. Stop one first.",
                ids.join(", ")
            ),
        )
    }

    pub(super) async fn run(
        &self,
        input: &Value,
        cx: &ToolCtx,
        plan: Plan,
        guard: &mut Guard<'_>,
    ) -> ToolDone {
        let kit = &self.kit;
        let Plan::Run {
            place,
            wait,
            confinement,
            input: stdin,
        } = plan
        else {
            unreachable!("a run call keeps a run plan")
        };
        let line = text(input, "command");
        let terminal = stdin == Stdin::Terminal;
        let command = Command {
            session: cx.session.clone(),
            call: cx.call.clone(),
            app: cx.app.clone(),
            folder: place.folder.clone(),
            dir: place.path.clone(),
            command: line.to_owned(),
            wait_ms: wait * 1000,
            confinement,
            env: command_env(&cx.session, kit.skills.as_deref(), terminal),
            input: stdin,
        };
        guard.running = true;
        let mut run = kit.backend.run(&command);
        // The run, until it ends or a stop is asked for.
        let mut stopped = false;
        let ran = std::future::poll_fn(|pcx| {
            {
                let mut kept = kit.kept();
                match kept.iter_mut().find(|k| k.key == guard.key) {
                    Some(k) if !k.stop => k.waker = Some(pcx.waker().clone()),
                    _ => stopped = true,
                }
            }
            if !stopped {
                return run.as_mut().poll(pcx).map(Some);
            }
            // The backend is asked first, so the command cannot become a
            // process after this last look at its run. A run that has no
            // result by now is given up.
            kit.backend.cancel(&guard.key.0, &guard.key.1);
            Poll::Ready(match run.as_mut().poll(pcx) {
                Poll::Ready(ran) => Some(ran),
                Poll::Pending => None,
            })
        })
        .await;
        drop(run);
        let ran = match ran {
            Some(ran) if !stopped => ran,
            taken => {
                // A command that was a process before the stop came is
                // ended by its id: the cancelled result names no process,
                // so nothing could end it later.
                if let Some(Ok(Ran::Running { process, .. })) = &taken {
                    let _ = kit.backend.stop(&cx.session, process).await;
                }
                guard.running = false;
                let mut done = ToolDone::cancelled();
                done.meta = Some(Value::object([
                    ("scope", Value::from(place.folder.as_str())),
                    ("backend", Value::from(kit.backend.name())),
                    ("path", Value::from(place.logical())),
                ]));
                return done;
            }
        };
        guard.running = false;
        let mut more: Facts = vec![("path", Value::from(place.logical()))];
        let mut cleaner = Cleaner::new();
        let done = match ran {
            Err(e) if e.code == code::TOO_MANY => {
                let done = fail(self.too_many(cx));
                self.failed(cx, done, &mut more)
            }
            Err(e) => self.failed(cx, fail(e), &mut more),
            Ok(Ran::Exited { code, output }) => {
                let first = match code {
                    Some(c) => {
                        more.push(("exit_code", Value::from(i64::from(c))));
                        format!("Exit code {c}.")
                    }
                    None => "Ended by a signal.".to_owned(),
                };
                let mut trailers = Vec::new();
                if line.trim_end().ends_with('&') {
                    trailers.push("A command that ends with & is ended with its shell. Use wait_seconds 0 to keep it running.".to_owned());
                }
                let reply = Reply {
                    first,
                    label: "Output:",
                    empty: "No output.",
                    output: cleaned(&mut cleaner, output, true),
                    trailers,
                    exit: code,
                };
                ToolDone::ok(self.reply(cx, reply, &mut more).await)
            }
            Ok(Ran::Running {
                process,
                output,
                terminal: has_terminal,
                waiting,
            }) => {
                kit.seen(&cx.session, &process);
                more.push(("process", Value::from(process.as_str())));
                more.push(("terminal", Value::Bool(has_terminal)));
                more.push(("waiting", Value::Bool(waiting)));
                let first = if waiting {
                    let started = kit.backend.processes(&cx.session);
                    let at = started.iter().find(|p| p.id == process).map(|p| p.started);
                    let s = at.map_or(0, |t| cx.now.saturating_sub(t) / 1000);
                    format!("Waiting for input after {s} s, as process {process}. Answer with process_write.")
                } else if wait == 0 {
                    format!("Started as process {process}. Read it with process_read; end it with process_stop.")
                } else {
                    format!("Still running after {wait} s, as process {process}. Read more with process_read; end it with process_stop.")
                };
                let mut trailers = Vec::new();
                if terminal && !has_terminal {
                    trailers.push("This process has a plain input pipe, not a terminal; programs may not show their prompts.".to_owned());
                }
                let output = cleaned(&mut cleaner, output, false);
                kit.session(&cx.session, |s| {
                    s.cleaners.insert(process.clone(), cleaner);
                    if terminal {
                        s.with_input.insert(process.clone());
                    }
                });
                let reply = Reply {
                    first,
                    label: "Output so far:",
                    empty: "No output yet.",
                    output,
                    trailers,
                    exit: None,
                };
                ToolDone::ok(self.reply(cx, reply, &mut more).await)
            }
            Ok(Ran::TimedOut { output }) => {
                let header = "The command passed its time limit and was ended. Run long work with a shorter wait and read it with process_read.";
                let reply = Reply {
                    first: header.to_owned(),
                    label: "Output:",
                    empty: "No output.",
                    output: cleaned(&mut cleaner, output, true),
                    trailers: Vec::new(),
                    exit: None,
                };
                let mut done = ToolDone::timeout(header);
                done.content = vec![Block::text(self.reply(cx, reply, &mut more).await)];
                done
            }
            Ok(Ran::Stopped { .. }) => ToolDone::cancelled(),
        };
        let mut done = done;
        done.meta = Some(self.meta(cx, &place.folder, more));
        done
    }
}

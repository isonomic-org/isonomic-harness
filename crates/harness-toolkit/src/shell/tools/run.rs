// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Running a resolved shell call and shaping its result: one text block
//! for the model that fits the cap, and meta for the person's view.

use super::super::text::fit;
use super::super::{refused, Command, Enforcement, Output, Ran};
use super::{fail, text, Guard, Plan, ShellTool};
use harness_core::{Block, Value};
use harness_tools::{ToolCtx, ToolDone};
use std::task::Poll;

fn with_output(header: String, label: &str, none: &str, output: &Output, cap: usize) -> String {
    if output.text.is_empty() && output.omitted == 0 {
        return format!("{header} {none}");
    }
    let room = cap.saturating_sub(header.len() + label.len() + 2);
    format!("{header}\n{label}\n{}", fit(output, room))
}

impl ShellTool {
    pub(super) async fn run(
        &self,
        input: &Value,
        cx: &ToolCtx,
        plan: Plan,
        guard: &mut Guard<'_>,
    ) -> ToolDone {
        let kit = &self.kit;
        let cap = Self::cap(cx);
        match plan {
            Plan::Run {
                place,
                wait,
                confinement,
            } => {
                let command = Command {
                    session: cx.session.clone(),
                    call: cx.call.clone(),
                    app: cx.app.clone(),
                    folder: place.folder.clone(),
                    dir: place.path.clone(),
                    command: text(input, "command").to_owned(),
                    wait_ms: wait * 1000,
                    confinement,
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
                    // The backend is asked first, so the command cannot
                    // become a process after this last look at its run. A
                    // run that has no result by now is given up.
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
                        // A command that was a process before the stop
                        // came is ended by its id: the cancelled result
                        // names no process, so nothing could end it later.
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
                let mut more = vec![("path", Value::from(place.logical()))];
                let ran_code = match &ran {
                    Ok(Ran::Exited { code, .. }) => Some(*code),
                    _ => None,
                };
                let mut done = match ran {
                    Err(e) => fail(e),
                    Ok(Ran::Exited { code, output }) => {
                        let header = match code {
                            Some(c) => {
                                more.push(("exit_code", Value::from(i64::from(c))));
                                format!("Exit code {c}.")
                            }
                            None => "Ended by a signal.".to_owned(),
                        };
                        ToolDone::ok(with_output(header, "Output:", "No output.", &output, cap))
                    }
                    Ok(Ran::Running { process, output }) => {
                        more.push(("process", Value::from(process.as_str())));
                        let header = format!(
                            "Still running after {wait} s, as process {process}. Read more with process_read; end it with process_stop."
                        );
                        ToolDone::ok(with_output(
                            header,
                            "Output so far:",
                            "No output yet.",
                            &output,
                            cap,
                        ))
                    }
                    Ok(Ran::TimedOut { output }) => {
                        let header = "The command passed its time limit and was ended. Run long work with a shorter wait and read it with process_read.";
                        let mut done = ToolDone::timeout(header);
                        done.content = vec![Block::text(with_output(
                            header.to_owned(),
                            "Output:",
                            "No output.",
                            &output,
                            cap,
                        ))];
                        done
                    }
                    Ok(Ran::Stopped { .. }) => ToolDone::cancelled(),
                };
                let exit = match &ran_code {
                    Some(c) => *c,
                    None => None,
                };
                self.report(cx, &mut done, &mut more, exit);
                done.meta = Some(kit.meta(cx, &place.folder, more));
                done
            }
            Plan::Process { id, scope } => {
                let stops = self.name() == "process_stop";
                let more = vec![("process", Value::from(id.as_str()))];
                let mut done = if stops {
                    match kit.backend.stop(&cx.session, &id).await {
                        Err(e) => fail(e),
                        Ok(output) => ToolDone::ok(with_output(
                            format!("Stopped process {id}."),
                            "Last output:",
                            "No new output.",
                            &output,
                            cap,
                        )),
                    }
                } else {
                    match kit.backend.read(&cx.session, &id).await {
                        Err(e) => fail(e),
                        Ok(p) => {
                            let header = match p.ended {
                                None => format!("Process {id} is still running."),
                                Some(e) => match e.code {
                                    Some(c) => format!("Process {id} ended with exit code {c}."),
                                    None => format!("Process {id} was ended by a signal."),
                                },
                            };
                            ToolDone::ok(with_output(
                                header,
                                "New output:",
                                "No new output.",
                                &p.output,
                                cap,
                            ))
                        }
                    }
                };
                let mut more = more;
                self.report(cx, &mut done, &mut more, None);
                done.meta = Some(kit.meta(cx, &scope, more));
                done
            }
        }
    }

    /// The enforcement, and what the backend refused: lines after the
    /// result's first line, and meta. `exit` is the exit code of a command
    /// that ended, for a refusal read from its output.
    fn report(
        &self,
        cx: &ToolCtx,
        done: &mut ToolDone,
        more: &mut Vec<(&'static str, Value)>,
        exit: Option<i32>,
    ) {
        let backend = &self.kit.backend;
        let level = backend.enforcement();
        // A backend that does not confine says nothing more: the result
        // reads as before.
        if level == Enforcement::None {
            return;
        }
        more.push(("enforcement", Value::from(level.as_str())));
        let (mut kept, mut total) = refused::keep(backend.refused(&cx.session, &cx.call));
        if kept.is_empty() {
            let said = done.content.iter().find_map(|b| match b {
                Block::Text { text } => Some(text.as_str()),
                _ => None,
            });
            if let Some(r) = said.and_then(|t| refused::infer(exit, t)) {
                (kept, total) = (vec![r], 1);
            }
        }
        if kept.is_empty() {
            return;
        }
        let lines = refused::lines(&kept, total);
        for b in &mut done.content {
            if let Block::Text { text } = b {
                *text = refused::insert(text, &lines);
                break;
            }
        }
        more.push(("refused", refused::meta(&kept)));
        more.push(("refused_count", Value::from(total as u64)));
    }
}

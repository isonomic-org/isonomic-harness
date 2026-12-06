// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Running a resolved shell call and shaping its result: one text block
//! for the model that fits the cap, and meta for the person's view.

use super::super::text::fit;
use super::super::{Command, Output, Ran};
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
                // The run, given up as soon as a stop is asked for.
                let ran = std::future::poll_fn(|pcx| {
                    {
                        let mut kept = kit.kept();
                        match kept.iter_mut().find(|k| k.key == guard.key) {
                            Some(k) if !k.stop => k.waker = Some(pcx.waker().clone()),
                            _ => return Poll::Ready(None),
                        }
                    }
                    run.as_mut().poll(pcx).map(Some)
                })
                .await;
                drop(run);
                let Some(ran) = ran else {
                    // The guard asks the backend to stop it.
                    let mut done = ToolDone::cancelled();
                    done.meta = Some(Value::object([
                        ("scope", Value::from(place.folder.as_str())),
                        ("backend", Value::from(kit.backend.name())),
                        ("path", Value::from(place.logical())),
                    ]));
                    return done;
                };
                guard.running = false;
                let mut more = vec![("path", Value::from(place.logical()))];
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
                done.meta = Some(kit.meta(cx, &scope, more));
                done
            }
        }
    }
}

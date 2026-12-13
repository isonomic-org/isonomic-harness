// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `cargo xtask report`: the gate's performance budgets.
//!
//! - Runtime overhead per step on a 200-event session: under 1 ms. Measured
//!   for the loop alone and for the whole host (MemoryHost: store, publish,
//!   dispatch), with an instant scripted model, so the time is the runtime's.
//! - Replaying 10,000 events (long-thread: decode the JSONL generation and
//!   rebuild its last request): under 100 ms.
//! - The memory block over 2,000 memories (rank them and place what fits
//!   the Intel profile's budget): under 20 ms.
//!
//! Each figure is the median of five runs.

use harness_core::*;
use harness_host::{AppKind, CreateOptions, Input as HostInput, MemoryHost};
use harness_log::history::request_for;
use harness_log::{decode, ModelEvent, ModelStop};
use harness_loop::{Config, Input, Output, Session};
use harness_memory::{block, Memory, MemoryKind, Origin, Place};
use harness_tools::{ToolDone, ToolOutput};
use std::time::{Duration, Instant};

const TURNS: usize = 17;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

/// A streamed event for the step that is running: the log's last
/// `step.start`.
fn model(s: &Session, event: ModelEvent) -> Input {
    let step = s.events().iter().rev().find_map(|e| match e.event {
        Event::StepStart(_) => e.step.clone(),
        _ => None,
    });
    Input::Model {
        step: step.expect("a step is running"),
        event,
    }
}

fn usage() -> Usage {
    Usage {
        input_tokens: 100,
        output_tokens: 10,
        ..Usage::default()
    }
}

/// The loop alone: (ms per step, events, steps).
fn loop_run() -> (f64, usize, usize) {
    let preset = harness_preset::builtin("chat")
        .and_then(|(_, p)| p.preset)
        .expect("chat preset");
    let now_tool = ToolSpec {
        scope: None,
        name: "now".into(),
        description: "The time.".into(),
        input_schema: Value::object([("type", Value::from("object"))]),
        kind: ToolKind::Engine,
        effects: vec![],
        concurrency: Concurrency::Parallel,
    };
    let cfg = Config::new(preset.clone(), Some(Profile::Standard), vec![now_tool]);
    let start = SessionStart {
        class: SessionClass::Interactive,
        app: AppId::from("chat"),
        principal: Principal {
            kind: PrincipalKind::User,
            id: None,
        },
        preset: preset.reference.clone(),
        parent: None,
        profile: Some(Profile::Standard),
        model: None,
        limits: None,
        components: None,
    };
    let mut t: Millis = 1_794_646_800_000;
    let (mut s, _) = Session::create(cfg, SessionId::from("ses_report"), start, t);
    let mut spent = Duration::ZERO;
    let mut steps = 0;
    let mut feed = |s: &mut Session, input: Input| -> Vec<Output> {
        t += 50;
        let t0 = Instant::now();
        let out = s.handle(t, input);
        spent += t0.elapsed();
        out
    };
    for i in 0..TURNS {
        let ctx = RequestContext {
            folders: Vec::new(),
            date: "2026-11-15".into(),
            time_zone: "America/New_York".into(),
            language: "en".into(),
            location: None,
        };
        feed(
            &mut s,
            Input::User {
                memory: None,
                content: vec![Block::text(format!("Question {i}: what time is it?"))],
                context: Some(ctx),
            },
        );
        let input = model(
            &s,
            ModelEvent::ToolCall {
                tool: "now".into(),
                input: "{}".into(),
            },
        );
        feed(&mut s, input);
        let input = model(
            &s,
            ModelEvent::Done {
                stop: ModelStop::ToolUse,
                usage: usage(),
            },
        );
        let outs = feed(&mut s, input);
        let call = outs.iter().find_map(|o| match o {
            Output::RunTool { call, .. } => Some(call.call.clone()),
            _ => None,
        });
        if let Some(call) = call {
            feed(
                &mut s,
                Input::Tool {
                    call,
                    output: ToolOutput::Done(ToolDone::ok("10:00")),
                },
            );
        }
        let input = model(&s, ModelEvent::Text(format!("It is 10:00 (answer {i}).")));
        feed(&mut s, input);
        let input = model(
            &s,
            ModelEvent::Done {
                stop: ModelStop::End,
                usage: usage(),
            },
        );
        feed(&mut s, input);
        if i == 0 {
            // The title step.
            let input = model(&s, ModelEvent::Text("Time questions".into()));
            feed(&mut s, input);
            let input = model(
                &s,
                ModelEvent::Done {
                    stop: ModelStop::End,
                    usage: usage(),
                },
            );
            feed(&mut s, input);
        }
    }
    for e in s.events() {
        if matches!(e.event, Event::StepStart(_)) {
            steps += 1;
        }
    }
    (
        spent.as_secs_f64() * 1000.0 / steps as f64,
        s.events().len(),
        steps,
    )
}

/// The whole host over MemoryHost: (ms per step, events, steps).
fn host_run() -> (f64, usize, usize) {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = m
        .block_on(
            m.host
                .create_session(&a, &PresetId::from("chat"), CreateOptions::default()),
        )
        .expect("session");
    for i in 0..TURNS {
        m.model.calls(&[("now", "{}")]);
        m.model.text(&format!("It is 10:00 (answer {i})."));
        if i == 0 {
            m.model.text("Time questions");
        }
    }
    let t0 = Instant::now();
    for i in 0..TURNS {
        let input = HostInput {
            content: vec![Block::text(format!("Question {i}: what time is it?"))],
            client_ref: None,
            user_action: None,
        };
        m.block_on(m.host.send(&a, &s, input)).expect("send");
    }
    let spent = t0.elapsed();
    let log = m.log(&s);
    let steps = log
        .iter()
        .filter(|e| matches!(e.event, Event::StepStart(_)))
        .count();
    (
        spent.as_secs_f64() * 1000.0 / steps as f64,
        log.len(),
        steps,
    )
}

/// Decode long-thread and rebuild its last request: (ms, events).
fn replay_run(jsonl: &str) -> (f64, usize) {
    let t0 = Instant::now();
    let g = decode(jsonl).expect("long-thread decodes");
    let last = g
        .events
        .iter()
        .rev()
        .find(|e| matches!(e.event, Event::StepStart(_)))
        .and_then(|e| e.step.clone())
        .expect("a step");
    let req = request_for(&g.events, &last).expect("rebuilds");
    std::hint::black_box(req.bytes());
    (t0.elapsed().as_secs_f64() * 1000.0, g.events.len())
}

/// 2,000 memories of every kind: some pinned, used and written at
/// different times, in the user's memory and an app's.
fn memories() -> Vec<Memory> {
    (0..2_000u32)
        .map(|i| Memory {
            reference: MemoryRef {
                id: MemoryId::new(format!("mem_{i:04}")),
                revision: 1 + i % 3,
                hash: format!("{:064x}", u128::from(i) * 2_654_435_761),
            },
            place: if i % 4 == 0 {
                Place::app("chat", None)
            } else {
                Place::user()
            },
            text: format!("Memory {i}: the person likes item {} best.", i * 7 % 101),
            kind: MemoryKind::ALL[i as usize % MemoryKind::ALL.len()],
            sensitive: false,
            origin: Origin::Person,
            source: None,
            at: 1_794_646_800_000 + u64::from(i * 7_919 % 2_000) * 60_000,
            pinned: i % 97 == 0,
            uses: u64::from(i * 31 % 17),
        })
        .collect()
}

/// Rank 2,000 memories and place what fits the Intel budget: (ms, placed).
fn block_run(all: &[Memory]) -> (f64, usize) {
    let tokens = block::budget(Some(&Profile::Intel)).tokens;
    let all = all.to_vec();
    let t0 = Instant::now();
    let placed = block::place(all, tokens);
    let refs = std::hint::black_box(block::refs(&placed));
    (t0.elapsed().as_secs_f64() * 1000.0, refs.len())
}

pub fn run() -> Result<(), String> {
    // The budgets are for optimized builds: a debug xtask re-runs itself in
    // release (set ISONOMIC_REPORT_DEBUG=1 to measure the debug build).
    if cfg!(debug_assertions) && std::env::var_os("ISONOMIC_REPORT_DEBUG").is_none() {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let status = std::process::Command::new(cargo)
            .args([
                "run",
                "--release",
                "--locked",
                "--quiet",
                "--package",
                "xtask",
                "--",
                "report",
            ])
            .current_dir(crate::workspace_root())
            .status()
            .map_err(|e| e.to_string())?;
        return if status.success() {
            Ok(())
        } else {
            Err("a budget was exceeded".into())
        };
    }
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    println!("cargo xtask report ({profile} build, median of 5 runs)\n");
    let mut lp = Vec::new();
    let mut hp = Vec::new();
    let mut rp = Vec::new();
    let mut bp = Vec::new();
    let mut placed = 0;
    let all = memories();
    let (mut le, mut ls, mut he, mut hs, mut re) = (0, 0, 0, 0, 0);
    let long = harness_testkit::fixtures::by_name("long-thread")
        .ok_or("no long-thread")?
        .jsonl();
    for _ in 0..5 {
        let (ms, e, s) = loop_run();
        lp.push(ms);
        (le, ls) = (e, s);
        let (ms, e, s) = host_run();
        hp.push(ms);
        (he, hs) = (e, s);
        let (ms, e) = replay_run(&long);
        rp.push(ms);
        re = e;
        let (ms, n) = block_run(&all);
        bp.push(ms);
        placed = n;
    }
    let rows = [
        (
            format!("loop overhead per step ({le} events, {ls} steps)"),
            median(lp),
            1.0,
        ),
        (
            format!("host overhead per step ({he} events, {hs} steps)"),
            median(hp),
            1.0,
        ),
        (
            format!("replay {re} events (decode + rebuild)"),
            median(rp),
            100.0,
        ),
        (
            format!("memory block over {} memories ({placed} placed)", all.len()),
            median(bp),
            20.0,
        ),
    ];
    let mut ok = true;
    println!("| Measure | Result | Budget | |\n| --- | --- | --- | --- |");
    for (name, value, budget) in rows {
        let pass = value < budget;
        ok &= pass;
        println!(
            "| {name} | {value:.3} ms | < {budget} ms | {} |",
            if pass { "pass" } else { "FAIL" }
        );
    }
    if ok {
        Ok(())
    } else {
        Err("a budget was exceeded".into())
    }
}

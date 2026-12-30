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
//! - The loop's overhead per step after 400 turns: at most 12 times that
//!   after 50, so a long thread's steps do not cost its whole log.
//!
//! - The screen part of each of twelve sample windows on the Intel
//!   profile: at most 1,200 bytes (`screen_context`).
//!
//! Each figure is the median of five runs. The report also prints, for
//! each fixture, how many replies kept the prefix of the request before
//! them and why the others did not; that part has no budget.

use harness_core::*;
use harness_host::{AppKind, CreateOptions, Input as HostInput, MemoryHost};
use harness_log::decode;
use harness_log::history::request_for;
use harness_memory::{block, Memory, MemoryKind, Origin, Place};
use std::time::Instant;

mod overhead;
mod prefix;
mod screen;

const TURNS: usize = 17;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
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
            screen: false,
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
                id: MemoryId::new(format!("m_{}", i + 1)),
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
            used: u64::from(i * 31 % 17) * 1_000,
            tainted: false,
        })
        .collect()
}

/// Rank 2,000 memories and place what fits the Intel budget: (ms, placed).
fn block_run(all: &[Memory]) -> (f64, usize) {
    let tokens = block::budget(Some(&Profile::Intel));
    let est = |t: &str| t.len().div_ceil(4) as u64;
    let t0 = Instant::now();
    let placed = block::build(all, &[], tokens, true, &est);
    let refs = std::hint::black_box(placed.refs);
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
        let (ms, e, s) = overhead::loop_run(TURNS);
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
    let step = overhead::measure();
    ok &= step.linear();
    println!("\n{step}");
    let (screen, fits) = screen::table();
    ok &= fits;
    println!("\n{screen}");
    println!("\n{}", prefix::table()?);
    if ok {
        Ok(())
    } else {
        Err("a budget was exceeded".into())
    }
}

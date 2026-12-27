// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Output that does not fit the cap: the whole cleaned text is kept once
//! and named in the one cut line, or the line says nothing was kept.

mod shell_common;

use harness_core::future::BoxFuture;
use harness_core::shell::OUTPUT_KEPT;
use harness_core::*;
use harness_toolkit::shell::clean::clean;
use harness_toolkit::shell::{ScriptedExec, ShellKit, Step};
use harness_toolkit::MemoryGrants;
use harness_tools::{KeptError, ResultStore, ToolCtx};
use shell_common::*;
use std::sync::{Arc, Mutex};

/// A store that records each text it is given, and keeps it or not.
struct Recording {
    keeps: bool,
    puts: Mutex<Vec<(CallId, String)>>,
}

impl ResultStore for Recording {
    fn put<'a>(
        &'a self,
        _: &'a SessionId,
        call: &'a CallId,
        text: &'a str,
    ) -> BoxFuture<'a, Result<usize, KeptError>> {
        self.puts
            .lock()
            .unwrap()
            .push((call.clone(), text.to_owned()));
        let kept = if self.keeps {
            Ok(text.len())
        } else {
            Err(KeptError::Failed("full".into()))
        };
        harness_core::future::ready(kept)
    }
    fn read<'a>(
        &'a self,
        _: &'a SessionId,
        _: &'a CallId,
    ) -> BoxFuture<'a, Result<String, KeptError>> {
        harness_core::future::ready(Err(KeptError::Unknown))
    }
    fn link<'a>(
        &'a self,
        _: &'a SessionId,
        _: &'a SessionId,
        _: &'a [CallId],
    ) -> BoxFuture<'a, ()> {
        harness_core::future::ready(())
    }
    fn forget<'a>(&'a self, _: &'a [SessionId]) -> BoxFuture<'a, ()> {
        harness_core::future::ready(())
    }
}

fn kept_kit(keeps: bool) -> (Kit, Arc<Recording>) {
    let design = folder("f1", "Design");
    let grants = Arc::new(MemoryGrants::new(vec![
        grant(Effect::ReadsPrivateData, design.clone()),
        grant(Effect::ExecutesCode, design),
    ]));
    let store = Arc::new(Recording {
        keeps,
        puts: Mutex::new(Vec::new()),
    });
    let exec = Arc::new(ScriptedExec::host());
    let kit = ShellKit::builder(exec.clone(), grants.clone())
        .results(store.clone())
        .build();
    let tools = kit.shell_tools();
    (
        Kit {
            exec,
            grants,
            tools,
        },
        store,
    )
}

fn capped(call: u32, cap: usize) -> ToolCtx {
    ToolCtx {
        result_cap: Some(cap),
        ..cx("s1", call)
    }
}

fn cut_lines(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|l| l.starts_with('[') && l.contains(" bytes left out here."))
        .collect()
}

// T-SHL-06-2
#[test]
fn cut_output_is_kept_whole_and_named_in_the_cut_line() {
    let (k, store) = kept_kit(true);
    let output: String = (0..480)
        .map(|n| format!("\u{1b}[1mline\u{1b}[0m {n}\n"))
        .collect();
    k.exec.on(
        "make",
        Step::Exit {
            code: 1,
            output: output.clone(),
        },
    );
    let done = k.go("run_command", &run_in("make"), &capped(3, 1024));
    let puts = store.puts.lock().unwrap().clone();
    assert_eq!(puts.len(), 1, "kept once");
    assert_eq!(puts[0].1, clean(&output), "the whole cleaned output");
    let lines = cut_lines(text(&done));
    assert_eq!(lines.len(), 1, "{}", text(&done));
    let n = lines[0][1..].split(' ').next().unwrap();
    assert!(n.parse::<usize>().is_ok());
    assert_eq!(
        lines[0],
        format!("[{n} bytes left out here. Read all of it with result_read cal_0003.]")
    );
    assert_eq!(meta(&done, "kept"), Some(&Value::from("cal_0003")));
}

// T-SHL-06-3
#[test]
fn the_kept_text_is_the_whole_cleaned_output() {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for case in 0..120u32 {
        let (k, store) = kept_kit(true);
        let lines = 1 + rng.next(2_000) as usize;
        let mut output = String::new();
        // Within what a backend keeps unread, so the run gives it all.
        for _ in 0..lines {
            if output.len() + 302 > OUTPUT_KEPT {
                break;
            }
            let width = rng.next(301) as usize;
            let glyph = ["a", "é", "\t", "\u{1b}[32m", "\r", "x"][rng.next(6) as usize];
            output.push_str(&glyph.repeat(width / glyph.len().max(1)));
            output.push('\n');
        }
        let cap = 1_024 + rng.next(16_384 - 1_024 + 1) as usize;
        k.exec.on(
            "gen",
            Step::Exit {
                code: 0,
                output: output.clone(),
            },
        );
        let done = k.go("run_command", &run_in("gen"), &capped(case, cap));
        let puts = store.puts.lock().unwrap().clone();
        let cut = !cut_lines(text(&done)).is_empty();
        assert!(text(&done).len() <= cap, "case {case}");
        if cut {
            assert_eq!(puts.len(), 1, "case {case}");
            assert_eq!(puts[0].1, clean(&output), "case {case}");
        } else {
            assert!(
                puts.is_empty(),
                "case {case}: the store is not called for output that fits"
            );
        }
    }
}

// T-SHL-06-4
#[test]
fn a_store_that_keeps_nothing_gives_the_file_hint() {
    let (k, _store) = kept_kit(false);
    let output: String = (0..480).map(|n| format!("line {n}\n")).collect();
    k.exec.on("make", Step::Exit { code: 0, output });
    let done = k.go("run_command", &run_in("make"), &capped(4, 1024));
    let lines = cut_lines(text(&done));
    assert_eq!(lines.len(), 1);
    assert!(lines[0].ends_with(" bytes left out here. Send long output to a file and read that.]"));
    assert!(!text(&done).contains("result_read"));
    assert_eq!(meta(&done, "kept"), None);
}

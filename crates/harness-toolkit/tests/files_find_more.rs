// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `search_files` going on with `after`, context around few hits, and a
//! walk that stops.

mod files_common;

use files_common::*;
use std::collections::BTreeSet;

/// The `after` token of a closing line, if the result has one.
fn token(text: &str) -> Option<String> {
    let last = text.lines().last()?;
    let rest = last.split("after = ").nth(1)?;
    Some(
        rest.split(" to go on")
            .next()?
            .trim_end_matches('.')
            .to_owned(),
    )
}

/// The hit rows of a result: `PATH:LINE: TEXT`.
fn hits(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| l.starts_with("Design/") && l.contains(": ") && !l.contains("- "))
        .map(str::to_owned)
        .collect()
}

/// Every hit row, following `after` until no closing line is left.
fn follow(b: &Bench, query: &str, cap: usize) -> Vec<String> {
    let mut rows = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..10_000 {
        let json = match &after {
            None => format!(r#"{{"path":"Design","query":"{query}","in":"text"}}"#),
            Some(a) => {
                format!(r#"{{"path":"Design","query":"{query}","in":"text","after":"{a}"}}"#)
            }
        };
        let got = b.run_cap("search_files", &json, Some(cap));
        let text = got.ok();
        assert!(text.len() <= cap, "a result passes {cap}");
        rows.extend(hits(text));
        match token(text) {
            Some(t) => after = Some(t),
            None => return rows,
        }
    }
    panic!("the search never ended")
}

// T-FIL-10-1
#[test]
fn text_search_resumes_after_the_last_hit() {
    let b = bench();
    let lines: String = (0..100).map(|n| format!("x {n:03}\n")).collect();
    b.fs.put("f1", "a.txt", &lines);
    let q = r#"{"path":"Design","query":"x","in":"text"}"#;
    let first = b.run_cap("search_files", q, Some(1024));
    let text = first.ok().to_owned();
    let last = text.lines().last().unwrap();
    assert!(
        last.contains(" more. Call again with after = Design/a.txt:"),
        "{last}"
    );
    let at = token(&text).unwrap();
    let k: usize = at.rsplit(':').next().unwrap().parse().unwrap();
    let json = format!(r#"{{"path":"Design","query":"x","in":"text","after":"{at}"}}"#);
    let second = b.run_cap("search_files", &json, Some(1024));
    let rows = hits(second.ok());
    assert!(rows[0].starts_with(&format!("Design/a.txt:{}: ", k + 1)));
    let all = follow(&b, "x", 1024);
    let want: Vec<String> = (0..100)
        .map(|n| format!("Design/a.txt:{}: x {n:03}", n + 1))
        .collect();
    assert_eq!(all, want);
}

// T-FIL-10-2
#[test]
fn token_outside_the_searched_folder_is_refused() {
    let b = bench();
    b.fs.put("f1", "a.txt", "x\n");
    b.fs.put("f2", "a.txt", "x\nx\nx\n");
    let got = b.run(
        "search_files",
        r#"{"path":"Design","query":"x","in":"text","after":"Notes/a.txt:3"}"#,
    );
    assert_eq!(got.code(), "tool.input");
    assert_eq!(got.text, "after is the value the last result gave.");
}

// T-FIL-10-3
#[test]
fn following_after_visits_every_hit_once() {
    let mut g = Gen(3);
    for tree in 0..50 {
        let b = bench();
        let files = 1 + g.below(12);
        let mut want = Vec::new();
        let mut budget = g.below(601);
        for f in 0..files {
            let mut content = String::new();
            let lines = g.below(120);
            for line in 1..=lines {
                if budget > 0 && g.below(2) == 0 {
                    budget -= 1;
                    content.push_str(&format!("hit {line}\n"));
                    want.push(format!("Design/d{f:02}.txt:{line}: hit {line}"));
                } else {
                    content.push_str("miss\n");
                }
            }
            b.fs.put("f1", &format!("d{f:02}.txt"), &content);
        }
        for cap in [1024, 2048, 8192] {
            let got = follow(&b, "hit", cap);
            let unique: BTreeSet<&String> = got.iter().collect();
            assert_eq!(unique.len(), got.len(), "tree {tree}: a row twice");
            if want.len() > 3 {
                assert_eq!(got, want, "tree {tree} at {cap}");
            } else {
                assert_eq!(got.len(), want.len(), "tree {tree} at {cap}");
            }
        }
    }
}

// T-FIL-11-1
#[test]
fn one_hit_shows_two_lines_each_side() {
    let b = bench();
    b.fs.put("f1", "a.txt", "l1\nl2\nl3\nl4\nl5\nl6\nl7\n");
    let got = b.run(
        "search_files",
        r#"{"path":"Design","query":"l4","in":"text"}"#,
    );
    assert_eq!(
        got.ok(),
        "Design/a.txt-2- l2\nDesign/a.txt-3- l3\nDesign/a.txt:4: l4\nDesign/a.txt-5- l5\nDesign/a.txt-6- l6\n"
    );
}

// T-FIL-11-2
#[test]
fn four_hits_show_no_context() {
    let b = bench();
    b.fs.put("f1", "a.txt", "x\ny\nx\ny\nx\ny\nx\n");
    let got = b.run(
        "search_files",
        r#"{"path":"Design","query":"x","in":"text"}"#,
    );
    assert_eq!(
        got.ok(),
        "Design/a.txt:1: x\nDesign/a.txt:3: x\nDesign/a.txt:5: x\nDesign/a.txt:7: x\n"
    );
}

// T-FIL-11-3
#[test]
fn context_is_dropped_when_it_does_not_fit() {
    let b = bench();
    let wide = "w".repeat(200);
    let mut content = String::new();
    for _ in 0..3 {
        content.push_str(&format!("{wide}\n{wide}\nneedle\n{wide}\n{wide}\n"));
    }
    b.fs.put("f1", "a.txt", &content);
    let got = b.run_cap(
        "search_files",
        r#"{"path":"Design","query":"needle","in":"text"}"#,
        Some(1024),
    );
    let text = got.ok();
    assert!(text.len() <= 1024, "{}", text.len());
    assert_eq!(
        text,
        "Design/a.txt:3: needle\nDesign/a.txt:8: needle\nDesign/a.txt:13: needle\n"
    );
}

// T-FIL-12-2
#[test]
fn walk_stops_at_the_entry_limit_and_says_so() {
    let b = bench();
    b.fs.walk_limits(100, 10);
    for n in 0..150 {
        b.fs.put("f1", &format!("f{n:03}.txt"), "x\n");
    }
    let got = b.run(
        "search_files",
        r#"{"path":"Design","query":"x","in":"text"}"#,
    );
    let text = got.ok();
    let first = text.lines().next().unwrap();
    assert_eq!(
        first,
        "Stopped after 100 entries; results are partial. Narrow the folder."
    );
}

// T-FIL-12-4
#[test]
fn a_dropped_search_stops_the_walk() {
    let b = bench();
    b.fs.walk_yield(10);
    for n in 0..500 {
        b.fs.put("f1", &format!("f{n:03}.txt"), "x\n");
    }
    let tool = b.tool("search_files");
    let q = input(r#"{"path":"Design","query":"x","in":"text"}"#);
    let cx = b.cx(None);
    poll(tool.access(&q, &cx).expect("resolves")).expect("allowed");
    let mut call = tool.call(&q, &cx);
    let mut poll_cx = std::task::Context::from_waker(std::task::Waker::noop());
    for _ in 0..3 {
        assert!(call.as_mut().poll(&mut poll_cx).is_pending());
    }
    drop(call);
    let visited = b.fs.visited();
    assert!(visited <= 30, "{visited}");
    assert_eq!(b.fs.dropped_walks(), 1);
    let other = b.cx(None);
    let read = input(r#"{"path":"Design/f000.txt"}"#);
    let reader = b.tool("read_file");
    poll(reader.access(&read, &other).expect("resolves")).expect("allowed");
    let mut next = reader.call(&read, &other);
    for _ in 0..10 {
        if next.as_mut().poll(&mut poll_cx).is_ready() {
            break;
        }
    }
    assert_eq!(b.fs.visited(), visited);
}

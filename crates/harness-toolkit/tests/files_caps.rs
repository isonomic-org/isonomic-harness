// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Invariant 9 over generated inputs: a files result never exceeds its
//! cap, and the pages of a read, a listing or a search cover the whole
//! content with no gap and no overlap. Inputs come from a small seeded
//! generator: long and multibyte lines, every line ending, long names and
//! paths, many entries, and caps from the smallest up.

use harness_core::*;
use harness_toolkit::files::contract::wait;
use harness_toolkit::files::{FilesKit, MemoryFs, MIN_CAP};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

/// A small deterministic generator (xorshift).
struct Gen(u64);

impl Gen {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> usize {
        (self.next() % n) as usize
    }

    fn word(&mut self, max: usize) -> String {
        const ALPHABET: &[&str] = &[
            "a", "b", "Z", "é", "漢", "🙂", " ", "\t", "-", "\u{2014}", ".",
        ];
        let len = self.below(max as u64 + 1);
        (0..len)
            .map(|_| ALPHABET[self.below(ALPHABET.len() as u64)])
            .collect()
    }

    fn content(&mut self) -> String {
        let mut out = String::new();
        for _ in 0..self.below(60) {
            let max = if self.below(6) == 0 { 2000 } else { 60 };
            out.push_str(&self.word(max));
            out.push_str(["\n", "\n", "\r\n", "\r"][self.below(4)]);
        }
        if self.below(2) == 0 {
            out.push_str(&self.word(40));
        }
        out
    }

    fn name(&mut self) -> String {
        let max = if self.below(4) == 0 { 240 } else { 20 };
        let n: String = self
            .word(max)
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        format!("n{}{n}", self.below(1_000_000))
    }

    fn cap(&mut self) -> usize {
        [MIN_CAP, 1500, 2048, 8192, 16_384][self.below(5)]
    }
}

fn run(tools: &[Arc<dyn Tool>], n: u32, name: &str, input: Value, cap: usize) -> ToolDone {
    let t = tools.iter().find(|t| t.spec().name == name).unwrap();
    let cx = ToolCtx {
        session: SessionId::from("s1"),
        app: AppId::from("chat"),
        call: CallId::from(format!("c{n}").as_str()),
        now: 0,
        child: None,
        result_cap: Some(cap),
        turn: None,
        asker: None,
        approved: false,
    };
    let done = match wait(t.access(&input, &cx).unwrap()) {
        Err(d) => d,
        Ok(_) => match wait(t.call(&input, &cx)) {
            ToolOutput::Done(d) => d,
            ToolOutput::Ask(_) => panic!("files tools never ask"),
        },
    };
    let size: usize = done
        .content
        .iter()
        .map(|b| match b {
            Block::Text { text } => text.len(),
            _ => 0,
        })
        .sum();
    assert!(size <= cap, "{name}: {size} bytes over a cap of {cap}");
    done
}

fn body(d: &ToolDone) -> String {
    d.content
        .iter()
        .map(|b| match b {
            Block::Text { text } => text.clone(),
            _ => String::new(),
        })
        .collect()
}

fn s(v: &str) -> Value {
    Value::from(v)
}

#[test]
fn read_pages_fit_the_cap_and_cover_the_file_exactly() {
    let mut g = Gen(0x9E37_79B9_7F4A_7C15);
    for case in 0..300 {
        let dir = if g.below(3) == 0 {
            g.name()
        } else {
            "d".into()
        };
        // A text extension: a random one may name a binary kind.
        let path = format!("{dir}/{}.txt", g.name());
        let content = g.content();
        read_covers(&format!("case {case}"), &path, &content, g.cap());
    }
}

/// Read `content` at `path` page by page under `cap`: every page fits, each
/// moves on, and together they are the file exactly.
fn read_covers(case: &str, path: &str, content: &str, cap: usize) {
    let fs = Arc::new(MemoryFs::new());
    fs.link("chat", "f1", "Design", false);
    fs.put("f1", path, content);
    let tools = FilesKit::new(fs).tools();
    let mut from = 1u64;
    let mut seen = String::new();
    let mut n = 0;
    loop {
        n += 1;
        let input = Value::object([
            ("path", s(&format!("Design/{path}"))),
            ("from_line", Value::from(from)),
        ]);
        let page = body(&run(&tools, n, "read_file", input, cap));
        let (header, text) = page
            .split_once('\n')
            .unwrap_or_else(|| panic!("{case}: {path}: {page}"));
        seen.push_str(text);
        match header.split("from_line = ").nth(1) {
            Some(next) => {
                let next: u64 = next.trim_end_matches('.').parse().unwrap();
                assert!(next > from, "{case}: a page must move on");
                from = next;
            }
            None => break,
        }
    }
    assert_eq!(seen, content, "{case}");
}

#[test]
fn listings_fit_the_cap_and_cover_every_entry_once() {
    let mut g = Gen(0xD1B5_4A32_D192_ED03);
    for case in 0..120 {
        let names: Vec<String> = (0..g.below(120)).map(|_| g.name()).collect();
        list_covers(&format!("case {case}"), names, g.cap());
    }
}

/// List a folder holding `names` page by page under `cap`: every page
/// fits, each moves on, and together they show every entry once.
fn list_covers(case: &str, mut names: Vec<String>, cap: usize) -> u32 {
    let fs = Arc::new(MemoryFs::new());
    fs.link("chat", "f1", "Design", false);
    names.sort();
    names.dedup();
    for name in &names {
        fs.put("f1", &format!("d/{name}"), "x");
    }
    fs.mkdir("f1", "d");
    let tools = FilesKit::new(fs).tools();
    let mut after = String::new();
    let mut rows = 0;
    let mut n = 0;
    loop {
        n += 1;
        let input = Value::object([("path", s("Design/d")), ("after", s(&after))]);
        let page = body(&run(&tools, n, "list_dir", input, cap));
        rows += page.lines().filter(|l| l.contains(" bytes  ")).count();
        match page.split("Call again with after = ").nth(1) {
            Some(rest) => {
                let next = rest.trim_end().trim_end_matches(" to go on.").to_owned();
                assert!(next > after, "{case}: a page must move on");
                after = next;
            }
            None => break,
        }
    }
    assert_eq!(rows, names.len(), "{case}");
    n
}

/// The generator does not shrink a failing case, so the smallest cases a
/// shrinker would reach are kept here by hand: the empty file, one line at
/// and around the display line's 512 bytes, a character that cannot be
/// split across a display line, each line ending alone and mixed, no
/// ending at the end, and the smallest caps; a listing that is empty, one
/// entry, exactly a page, one past it, and names at the clipping length;
/// and the linked folders' root listing, linked out of order.
#[test]
fn the_smallest_cases_are_kept_by_hand() {
    let wide = |n: usize| "🙂".repeat(n);
    let reads: Vec<(&str, String)> = vec![
        ("empty", String::new()),
        ("one ending", "\n".into()),
        ("only CR", "a\rb\rc\r".into()),
        ("only CRLF", "a\r\nb\r\n".into()),
        ("mixed endings", "a\nb\r\nc\rd".into()),
        ("no last ending", "a\nb".into()),
        ("511 bytes", "a".repeat(511)),
        ("512 bytes", "a".repeat(512)),
        ("513 bytes", "a".repeat(513)),
        ("512 then ending", format!("{}\n", "a".repeat(512))),
        ("wide across 512", format!("{}{}", "a".repeat(510), wide(2))),
        ("wide only", wide(600)),
        ("one long line", "é".repeat(5000)),
        ("two cuts then ending", format!("{}\n", "a".repeat(1025))),
        ("many short lines", "x\n".repeat(3000)),
        ("blank lines", "\n\n\r\n\r\n".repeat(400)),
    ];
    for (what, content) in &reads {
        for cap in [MIN_CAP, MIN_CAP + 1, 1500, 2048] {
            read_covers(&format!("{what} at {cap}"), "d/f.txt", content, cap);
        }
    }
    let name = |i: usize, len: usize| format!("{i:03}{}", "n".repeat(len));
    let lists: Vec<(&str, Vec<String>)> = vec![
        ("empty", vec![]),
        ("one", vec!["a".into()]),
        ("at the clip", (0..12).map(|i| name(i, 157)).collect()),
        ("past the clip", (0..12).map(|i| name(i, 158)).collect()),
        // 3 + 4 * 40 bytes: the clip at 157 backs off to a character.
        (
            "wide past the clip",
            (0..12).map(|i| format!("{i:03}{}", wide(40))).collect(),
        ),
    ];
    for (what, names) in lists {
        for cap in [MIN_CAP, 1500, 2048] {
            list_covers(&format!("{what} at {cap}"), names.clone(), cap);
        }
    }
    // Exactly a page, and one past it: the last row fits with no room
    // kept for the line that says how to go on.
    for cap in [MIN_CAP, 1500, 2048] {
        let names = |n: usize| (0..n).map(|i| name(i, 10)).collect::<Vec<_>>();
        let full = (1..400)
            .take_while(|&n| list_covers(&format!("{n} at {cap}"), names(n), cap) == 1)
            .last()
            .unwrap();
        assert_eq!(list_covers("one past", names(full + 1), cap), 2, "{cap}");
    }
    // The root listing of linked folders, linked against their labels'
    // order: a listing that paged in link order, not by label, fails here.
    for cap in [MIN_CAP, 1500] {
        let labels: Vec<String> = (0..400).rev().map(|i| format!("L{i:03}")).collect();
        let linked = |n: usize| {
            labels[400 - n..]
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
        };
        let full = (2..400)
            .take_while(|&n| roots_cover(&format!("{n} at {cap}"), &linked(n), cap) == 1)
            .last()
            .unwrap();
        assert_eq!(roots_cover("one past", &linked(full + 1), cap), 2, "{cap}");
        roots_cover("several pages", &linked((3 * full).min(400)), cap);
    }
}

/// Search pages fit the cap and, followed by `after`, show every hit once
/// in the order of one search over everything.
#[test]
fn search_pages_cover_every_hit_once_in_order() {
    let mut g = Gen(0xA076_1D64_78BD_642F);
    for case in 0..20 {
        let fs = Arc::new(MemoryFs::new());
        fs.link("chat", "f1", "Design", false);
        for _ in 0..g.below(16) + 1 {
            let path = format!("{}/{}", g.name(), g.name());
            fs.put("f1", &path, &g.content());
        }
        let tools = FilesKit::new(fs).tools();
        let cap = g.cap();
        let text = g.below(2) == 0;
        // Every generated name starts with `n`, so a name search pages.
        let query = if text { "Z-" } else { "n" };
        let input = |after: usize| {
            Value::object([
                ("path", s("Design")),
                ("query", s(query)),
                ("in", s(if text { "text" } else { "names" })),
                ("after", Value::from(after as u64)),
            ])
        };
        let whole = body(&run(&tools, 0, "search_files", input(0), 1 << 30));
        let mut rows = String::new();
        let (mut after, mut n) = (0, 0);
        loop {
            n += 1;
            assert!(n < 2000, "case {case}: too many pages");
            let page = body(&run(&tools, n, "search_files", input(after), cap));
            let (shown, next) = match page.split_once(" more. Call again with after = ") {
                Some((head, rest)) => {
                    let head = &head[..head.rfind('\n').map_or(0, |i| i + 1)];
                    let next = rest.trim_end().trim_end_matches(" to go on.");
                    (head.to_owned(), Some(next.parse::<usize>().unwrap()))
                }
                None => (page.clone(), None),
            };
            rows.push_str(&shown);
            match next {
                Some(next) => {
                    assert!(next > after, "case {case}: a page must move on");
                    assert_eq!(next, rows.lines().count(), "case {case}");
                    after = next;
                }
                None => break,
            }
        }
        assert_eq!(rows, whole, "case {case}");
    }
}

#[test]
fn the_linked_folders_page_in_one_order_whatever_order_they_were_linked_in() {
    let mut g = Gen(0x2545_F491_4F6C_DD1D);
    for case in 0..40 {
        let mut labels: Vec<String> = (0..1 + g.below(150)).map(|_| g.name()).collect();
        labels.sort();
        labels.dedup();
        // Link them in an order that is not the labels' order.
        let mut order: Vec<usize> = (0..labels.len()).collect();
        for i in (1..order.len()).rev() {
            order.swap(i, g.below(i as u64 + 1));
        }
        let linked: Vec<&str> = order.iter().map(|&i| labels[i].as_str()).collect();
        roots_cover(&format!("case {case}"), &linked, g.cap());
    }
}

/// Link folders labelled `linked`, in that order, and list them page by
/// page under `cap`: every page fits and moves on, and together they show
/// every folder once, in the labels' order. Gives the number of pages.
fn roots_cover(case: &str, linked: &[&str], cap: usize) -> u32 {
    let fs = Arc::new(MemoryFs::new());
    for (i, label) in linked.iter().enumerate() {
        fs.link("chat", &format!("f{i}"), label, false);
    }
    let mut labels: Vec<&str> = linked.to_vec();
    labels.sort_unstable();
    let tools = FilesKit::new(fs).tools();
    let mut after = String::new();
    let mut seen = Vec::new();
    let mut n = 0;
    loop {
        n += 1;
        let input = Value::object([("path", s("")), ("after", s(&after))]);
        let page = body(&run(&tools, n, "list_dir", input, cap));
        seen.extend(
            page.lines()
                .skip(1)
                .filter_map(|l| l.strip_suffix('/'))
                .map(str::to_owned),
        );
        match page.split("Call again with after = ").nth(1) {
            Some(rest) => {
                let next = rest.trim_end().trim_end_matches(" to go on.").to_owned();
                assert!(next > after, "{case}: a page must move on");
                after = next;
            }
            None => break,
        }
    }
    // A long label is shown cut, so compare what is shown.
    assert_eq!(seen.len(), labels.len(), "{case}");
    for (shown, label) in seen.iter().zip(&labels) {
        let shown = shown.strip_suffix("...").unwrap_or(shown);
        assert!(label.starts_with(shown), "{case}: {shown}");
    }
    n
}

#[test]
fn a_long_name_takes_a_page_of_its_own_or_is_named_as_too_long() {
    let fs = Arc::new(MemoryFs::new());
    let long = "M".repeat(700);
    for (i, label) in ["Alpha", "Beta", long.as_str(), "Zeta"].iter().enumerate() {
        fs.link("chat", &format!("f{i}"), label, false);
    }
    let tools = FilesKit::new(fs.clone()).tools();
    let list = |n: u32, after: &str| {
        let input = Value::object([("path", s("")), ("after", s(after))]);
        run(&tools, n, "list_dir", input, MIN_CAP)
    };
    // A long label is shown cut, and the page still fits.
    let all = body(&list(1, ""));
    assert!(
        all.contains("Beta/\nMMM") && all.contains(".../\nZeta/\n"),
        "{all}"
    );
    // A name no page can continue from stops the page before it, and is
    // named in the failure when the model goes on.
    let huge = "H".repeat(1500);
    fs.link("chat", "f9", &huge, false);
    let first = body(&list(2, ""));
    assert!(first.ends_with("after = Beta to go on.\n"), "{first}");
    let failed = list(3, "Beta");
    assert_eq!(failed.error.as_ref().unwrap().code, "files.too_large");
    assert!(body(&failed).contains("HHHH"), "{}", body(&failed));
}

#[test]
fn every_other_result_fits_the_cap() {
    let mut g = Gen(0x2545_F491_4F6C_DD1D);
    for _ in 0..150 {
        let fs = Arc::new(MemoryFs::new());
        for i in 0..g.below(40) + 1 {
            fs.link(
                "chat",
                &format!("f{i}"),
                &format!("L{i}{}", g.name()),
                i % 2 == 1,
            );
        }
        let label = fs_label(&fs);
        let mut paths = Vec::new();
        for _ in 0..g.below(30) + 1 {
            let path = format!("{}/{}", g.name(), g.name());
            fs.put("f0", &path, &g.content());
            paths.push(path);
        }
        let tools = FilesKit::new(fs).tools();
        let cap = g.cap();
        let path = format!("{label}/{}", paths[0]);
        let query = g.word(3000);
        let find = g.word(8);
        let cases: Vec<(&str, Value)> = vec![
            ("list_dir", Value::object([("path", s(""))])),
            (
                "read_file",
                Value::object([("path", s(&format!("/{query}")))]),
            ),
            (
                "write_file",
                Value::object([("path", s(&format!("Nowhere/{query}")))]),
            ),
            (
                "search_files",
                Value::object([("path", s(&label)), ("query", s("n"))]),
            ),
            (
                "search_files",
                Value::object([("path", s(&label)), ("query", s(&query))]),
            ),
            (
                "search_files",
                Value::object([("path", s(&label)), ("query", s("a")), ("in", s("text"))]),
            ),
            (
                "read_file",
                Value::object([("path", s(&format!("{path}/missing/{query}")))]),
            ),
            (
                "edit_file",
                Value::object([
                    ("path", s(&path)),
                    ("find", s(&find)),
                    ("replace", s(&query)),
                ]),
            ),
            (
                "edit_file",
                Value::object([("path", s(&path)), ("find", s("a")), ("replace", s("b"))]),
            ),
            (
                "write_file",
                Value::object([("path", s(&path)), ("text", s(&query))]),
            ),
            (
                "move_path",
                Value::object([("from", s(&path)), ("to", s(&format!("{path}2")))]),
            ),
            (
                "trash_path",
                Value::object([("path", s(&format!("{path}2")))]),
            ),
        ];
        for (n, (name, input)) in cases.into_iter().enumerate() {
            run(&tools, n as u32, name, input, cap);
        }
    }
}

fn fs_label(fs: &MemoryFs) -> String {
    use harness_toolkit::files::FileSystem;
    fs.linked(&AppId::from("chat"))[0].label.clone()
}

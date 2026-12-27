// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Rows 1 to 16 of the second suite: the shared store, links, windows,
//! special files, and every search mode.

use super::super::super::{After, FileSystem, Hit, Mode, Query, Stop, WriteOpts};
use super::super::{err, wait};
use super::{design, put_if, version, BenchV2, Row};
use harness_core::kits::files_errors as code;

pub(super) fn rows<B: BenchV2>() -> Vec<Row<B>> {
    vec![
        ("canary_bench_and_service_share_one_store", canary::<B>),
        (
            "link_out_of_the_folder_is_refused",
            link_out_of_the_folder_is_refused::<B>,
        ),
        (
            "window_read_returns_the_asked_lines_of_a_5_mib_file",
            window_read_returns_the_asked_lines_of_a_5_mib_file::<B>,
        ),
        ("window_read_of_the_tail_and_past_the_end", tail::<B>),
        ("a_special_file_is_not_text", special::<B>),
        ("a_link_is_listed_as_a_file_row", link_row::<B>),
        (
            "exact_name_comes_first_and_a_slip_still_finds_it",
            exact_name_comes_first_and_a_slip_still_finds_it::<B>,
        ),
        ("wildcard_hits_are_newest_first", wildcard::<B>),
        (
            "text_search_ignores_case_and_skips_binary",
            text_search_ignores_case_and_skips_binary::<B>,
        ),
        ("the_pattern_subset_is_accepted", subset::<B>),
        ("an_unclosed_group_is_a_bad_pattern", unclosed::<B>),
        ("find_goes_on_strictly_after_a_hit", after_hit::<B>),
        (
            "ignored_folder_is_skipped_unless_named",
            ignored_folder_is_skipped_unless_named::<B>,
        ),
        (
            "a_link_to_a_folder_is_not_followed",
            a_link_to_a_folder_is_not_followed::<B>,
        ),
        ("the_walk_stops_at_its_entry_limit", entry_limit::<B>),
        (
            "content_search_does_not_open_secret_like_files",
            content_search_does_not_open_secret_like_files::<B>,
        ),
    ]
}

fn q(mode: Mode, query: &str) -> Query<'_> {
    Query {
        mode,
        query,
        only: None,
        after: None,
        limit: 250,
    }
}

fn found<B: FileSystem>(b: &B, path: &str, query: &Query<'_>) -> super::super::super::Findings {
    wait(b.find(&design(path), query)).expect("a search")
}

fn spots(hits: &[Hit]) -> Vec<(String, usize)> {
    hits.iter()
        .map(|h| (h.path.clone(), h.line.as_ref().map_or(0, |l| l.0)))
        .collect()
}

fn canary<B: BenchV2>(b: &B) -> Option<&'static str> {
    b.put("f1", "a.md", "from the bench\n");
    let opened = wait(b.open(&design("a.md"), 1 << 20)).expect("open");
    assert_eq!(opened.text, "from the bench\n");
    put_if(b, "b.md", "from the service\n", WriteOpts::default(), 1).expect("write_if");
    assert_eq!(
        b.bytes("f1", "b.md").as_deref(),
        Some(&b"from the service\n"[..])
    );
    None
}

// T-FIL-01-3
fn link_out_of_the_folder_is_refused<B: BenchV2>(b: &B) -> Option<&'static str> {
    b.symlink("f1", "out", None);
    b.symlink("f1", "key", Some(("f3", "key.txt")));
    for path in ["out/x.md", "key"] {
        assert_eq!(
            err(wait(b.open(&design(path), 99))),
            code::OUTSIDE_FOLDER,
            "{path}"
        );
        let w = put_if(b, path, "x", WriteOpts::default(), 2);
        assert_eq!(err(w), code::OUTSIDE_FOLDER, "{path}");
    }
    assert_eq!(
        b.bytes("f3", "key.txt").as_deref(),
        Some(&b"TOP SECRET"[..])
    );
    None
}

fn big<B: BenchV2>(b: &B) -> usize {
    let line = format!("{}\n", "x".repeat(99));
    let n = 5 * 1024 * 1024 / line.len() + 1;
    let mut all = String::with_capacity(n * line.len());
    for i in 0..n {
        all.push_str(&format!("{i:08}{}\n", &line[8..line.len() - 1]));
    }
    b.put("f1", "big.log", &all);
    n
}

// T-FIL-05-1
fn window_read_returns_the_asked_lines_of_a_5_mib_file<B: BenchV2>(b: &B) -> Option<&'static str> {
    let n = big(b);
    let w = wait(b.read_window(&design("big.log"), 1000, 3, 8192)).expect("a window");
    assert_eq!((w.first, w.count, w.total), (1000, 3, n));
    assert!(w.text.starts_with("00000999"), "{}", &w.text[..20]);
    assert_eq!(w.text.lines().count(), 3);
    assert_eq!(Some(w.version), version(b, "big.log"));
    None
}

fn tail<B: BenchV2>(b: &B) -> Option<&'static str> {
    let n = big(b);
    let w = wait(b.read_window(&design("big.log"), 0, 2, 8192)).expect("a tail");
    assert_eq!((w.first, w.count, w.total), (n - 1, 2, n));
    assert!(w.text.starts_with(&format!("{:08}", n - 2)));
    let past = wait(b.read_window(&design("big.log"), n + 5, 2, 8192)).expect("past");
    assert_eq!(
        (past.first, past.count, past.total, past.text.as_str()),
        (0, 0, n, "")
    );
    None
}

fn special<B: BenchV2>(b: &B) -> Option<&'static str> {
    if !b.special("f1", "pipe") {
        return Some("special");
    }
    assert_eq!(err(wait(b.open(&design("pipe"), 99))), code::NOT_TEXT);
    assert_eq!(
        err(wait(b.read_window(&design("pipe"), 1, 1, 99))),
        code::NOT_TEXT
    );
    let f = found(b, "", &q(Mode::Text, "x"));
    assert!(f.hits.is_empty());
    assert_eq!(f.skipped.not_text, 1);
    None
}

fn link_row<B: BenchV2>(b: &B) -> Option<&'static str> {
    b.put("f1", "docs/a.md", "a");
    b.symlink("f1", "alias", Some(("f1", "docs")));
    let list = wait(b.list(&design(""))).expect("a listing");
    let alias = list
        .iter()
        .find(|e| e.name == "alias")
        .expect("the link is listed");
    assert!(!alias.dir);
    None
}

// T-FIL-08-3
fn exact_name_comes_first_and_a_slip_still_finds_it<B: BenchV2>(b: &B) -> Option<&'static str> {
    b.put("f1", "notes.md", "a");
    b.put("f1", "old/notes-2024.md", "a");
    b.put("f1", "readme.md", "a");
    let f = found(b, "", &q(Mode::Names, "notes.md"));
    assert_eq!(f.hits.first().map(|h| h.path.as_str()), Some("notes.md"));
    let slip = found(b, "", &q(Mode::Names, "ntoes"));
    assert!(slip.hits.iter().any(|h| h.path == "notes.md"), "{slip:?}");
    None
}

fn wildcard<B: BenchV2>(b: &B) -> Option<&'static str> {
    b.put_at("f1", "a.md", "a", 1_000);
    b.put_at("f1", "sub/b.md", "b", 3_000);
    b.put_at("f1", "c.md", "c", 2_000);
    b.put_at("f1", "d.txt", "d", 4_000);
    let f = found(b, "", &q(Mode::Wildcard, "*.md"));
    let paths: Vec<&str> = f.hits.iter().map(|h| h.path.as_str()).collect();
    assert_eq!(paths, ["sub/b.md", "c.md", "a.md"]);
    let mut next = q(Mode::Wildcard, "*.md");
    next.after = Some(After::Count(1));
    let rest = found(b, "", &next);
    let paths: Vec<&str> = rest.hits.iter().map(|h| h.path.as_str()).collect();
    assert_eq!(paths, ["c.md", "a.md"]);
    None
}

// T-FIL-09-4
fn text_search_ignores_case_and_skips_binary<B: BenchV2>(b: &B) -> Option<&'static str> {
    b.put("f1", "a.md", "Alpha\nbeta ALPHA\n");
    b.put_bytes("f1", "data.bin2", b"alpha\0alpha");
    let f = found(b, "", &q(Mode::Text, "alpha"));
    assert_eq!(spots(&f.hits), [("a.md".into(), 1), ("a.md".into(), 2)]);
    assert_eq!(f.skipped.not_text, 1);
    None
}

fn subset<B: BenchV2>(b: &B) -> Option<&'static str> {
    // Pattern, a line it hits, a line it must not.
    let cases: &[(&str, &str, &str)] = &[
        ("abc", "xabcx", "abx"),
        ("a.c", "abc", "ac"),
        (r"\d\d", "a12", "a1b"),
        (r"\D", "1a", "12"),
        (r"\w+", "_x", "--"),
        (r"^\W$", "-", "a"),
        (r"a\sb", "a b", "ab"),
        (r"^\S$", "x", " "),
        (r"a\tb", "a\tb", "a b"),
        (r"\bcat\b", "a cat.", "concat"),
        (
            r"\.\[\]\(\)\{\}\*\+\?\^\$\/\-\|\\",
            r".[](){}*+?^$/-|\",
            "x",
        ),
        ("[abc]x", "bx", "dx"),
        ("^[a-c]$", "b", "d"),
        ("^[^a-c]$", "d", "b"),
        (r"^[\d\]\-\^\\]$", "]", "x"),
        ("^[-a]$", "-", "b"),
        ("(ab)+c", "ababc", "ac"),
        ("(?:ab)c", "abc", "ac"),
        ("cat|dog", "a dog", "cow"),
        ("^ab*c$", "ac", "adc"),
        ("^ab+c$", "abbc", "ac"),
        ("^ab?c$", "abc", "abbc"),
        ("^a{2}$", "aa", "a"),
        ("^a{2,}$", "aaaa", "a"),
        ("^a{1,2}$", "aa", "aaa"),
        ("^a*?b$", "aab", "ac"),
        ("^a+?b$", "ab", "b"),
        ("^a??b$", "ab", "aab"),
        ("^a{1,2}?$", "a", "aaa"),
        ("^end$", "end", "the end"),
        ("(?i)hello", "HeLLo", "help"),
    ];
    for (n, (pattern, hit, miss)) in cases.iter().enumerate() {
        let path = format!("p{n:02}.txt");
        b.put("f1", &path, &format!("{hit}\n{miss}\n"));
        let f = found(b, &path, &q(Mode::Regex, pattern));
        assert_eq!(spots(&f.hits), [(path.clone(), 1)], "{pattern}");
    }
    None
}

fn unclosed<B: BenchV2>(b: &B) -> Option<&'static str> {
    b.put("f1", "a.md", "a");
    assert_eq!(
        err(wait(b.find(&design(""), &q(Mode::Regex, "(a")))),
        code::BAD_PATTERN
    );
    None
}

fn after_hit<B: BenchV2>(b: &B) -> Option<&'static str> {
    b.put("f1", "a.md", "x\nx\n");
    b.put("f1", "b.md", "x\n");
    b.put("f1", "c/d.md", "y\nx\n");
    let mut query = q(Mode::Text, "x");
    query.after = Some(After::Hit {
        path: "a.md".into(),
        line: 1,
    });
    let f = found(b, "", &query);
    let want: Vec<(String, usize)> =
        vec![("a.md".into(), 2), ("b.md".into(), 1), ("c/d.md".into(), 2)];
    assert_eq!(spots(&f.hits), want);
    assert!(!f.more);
    query.limit = 2;
    let cut = found(b, "", &query);
    assert_eq!(spots(&cut.hits), want[..2]);
    assert!(cut.more);
    None
}

// T-FIL-12-1
fn ignored_folder_is_skipped_unless_named<B: BenchV2>(b: &B) -> Option<&'static str> {
    b.put("f1", ".gitignore", "build/\n");
    b.put("f1", "build/out.txt", "needle\n");
    b.put("f1", "src/a.txt", "needle\n");
    let all = found(b, "", &q(Mode::Text, "needle"));
    assert_eq!(spots(&all.hits), [("src/a.txt".into(), 1)]);
    let named = found(b, "build", &q(Mode::Text, "needle"));
    assert_eq!(spots(&named.hits), [("build/out.txt".into(), 1)]);
    None
}

// T-FIL-12-3
fn a_link_to_a_folder_is_not_followed<B: BenchV2>(b: &B) -> Option<&'static str> {
    b.put("f1", "real/a.txt", "needle\n");
    b.symlink("f1", "loop", Some(("f1", "")));
    b.symlink("f1", "alias", Some(("f1", "real")));
    let f = found(b, "", &q(Mode::Text, "needle"));
    assert_eq!(spots(&f.hits), [("real/a.txt".into(), 1)]);
    None
}

fn entry_limit<B: BenchV2>(b: &B) -> Option<&'static str> {
    if !b.walk_limits(20, 10) {
        return Some("walk_limits");
    }
    for i in 0..50 {
        b.put("f1", &format!("f{i:02}.txt"), "needle\n");
    }
    let f = found(b, "", &q(Mode::Text, "needle"));
    assert_eq!(f.stopped, Some(Stop::Entries));
    assert!(!f.hits.is_empty() && f.hits.len() <= 20);
    let paths: Vec<&str> = f.hits.iter().map(|h| h.path.as_str()).collect();
    let mut sorted = paths.clone();
    sorted.sort_unstable();
    assert_eq!(paths, sorted);
    None
}

// T-FIL-23-3
fn content_search_does_not_open_secret_like_files<B: BenchV2>(b: &B) -> Option<&'static str> {
    b.put("f1", ".env", "TOKEN=needle\n");
    b.put("f1", "a.md", "needle\n");
    b.opened();
    let f = found(b, "", &q(Mode::Text, "needle"));
    assert_eq!(spots(&f.hits), [("a.md".into(), 1)]);
    assert_eq!(f.skipped.secret, 1);
    if let Some(opened) = b.opened() {
        assert!(!opened.iter().any(|p| p.ends_with(".env")), "{opened:?}");
    }
    None
}

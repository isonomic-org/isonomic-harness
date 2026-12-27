// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `read_file`: pages, tails, the window read, display lines and what is
//! refused before anything is opened.

mod files_common;

use files_common::*;
use harness_core::*;
use harness_toolkit::files::lines::{display_lines, display_starts};
use harness_toolkit::files::{FileSystem, Place};

fn place(path: &str) -> Place {
    Place {
        app: AppId::from("chat"),
        folder: "f1".into(),
        label: "Design".into(),
        read_only: false,
        path: path.into(),
    }
}

fn three_hundred() -> Bench {
    let b = bench();
    b.fs.put("f1", "a.txt", &"0123456789abcdef\n".repeat(300));
    b
}

/// The text after a page's header line.
fn body(text: &str) -> &str {
    text.split_once('\n').map_or("", |(_, rest)| rest)
}

// T-FIL-02-1
#[test]
fn first_page_names_the_next_line() {
    let b = three_hundred();
    let page = b.run_cap("read_file", r#"{"path":"Design/a.txt"}"#, Some(1024));
    let text = page.ok();
    let head = "Design/a.txt, lines 1 to 56 of 300. Go on with from_line = 57.\n";
    assert!(text.starts_with(head), "{text}");
    assert_eq!(body(text), "0123456789abcdef\n".repeat(56));
    assert!(text.len() <= 1024);
}

// T-FIL-02-2
#[test]
fn negative_from_line_reads_the_tail() {
    let b = bench();
    let lines: String = (1..=10).map(|n| format!("l{n}\n")).collect();
    b.fs.put("f1", "a.txt", &lines);
    let tail = b.run("read_file", r#"{"path":"Design/a.txt","from_line":-3}"#);
    assert_eq!(
        tail.ok(),
        "Design/a.txt, lines 8 to 10 of 10.\nl8\nl9\nl10\n"
    );
}

/// Follow `from_line` from the first page to the last.
fn read_all(b: &Bench, path: &str, cap: usize) -> String {
    let mut from = 1u64;
    let mut seen = String::new();
    loop {
        let json = format!(r#"{{"path":"{path}","from_line":{from}}}"#);
        let page = b.run_cap("read_file", &json, Some(cap));
        let text = page.ok();
        assert!(text.len() <= cap, "{path}: a page passes {cap}");
        let (head, rest) = text.split_once('\n').unwrap_or((text, ""));
        seen.push_str(rest);
        match head.split("from_line = ").nth(1) {
            Some(next) => {
                let next: u64 = next.trim_end_matches('.').parse().unwrap();
                assert!(next > from, "{path}: a page moves on");
                from = next;
            }
            None => return seen,
        }
    }
}

// T-FIL-02-3
#[test]
fn pages_concatenate_to_the_file() {
    let mut g = Gen(7);
    let b = bench();
    for n in 0..200 {
        let lines = g.below(2001);
        let mut content = String::new();
        for i in 0..lines {
            // Widths from 0 to 1,500; most lines are short, so pages
            // are many but each file stays quick to page through.
            let width = if g.below(20) == 0 {
                g.below(1501)
            } else {
                g.below(80)
            };
            content.push_str(&"x".repeat(width));
            let last = i + 1 == lines;
            content.push_str(match g.below(3) {
                0 => "\n",
                1 => "\r\n",
                _ if last => "",
                _ => "\n",
            });
        }
        let path = format!("Design/g{n}.txt");
        b.fs.put("f1", &format!("g{n}.txt"), &content);
        let cap = [1024, 2048, 8192][n % 3];
        assert_eq!(read_all(&b, &path, cap), content, "{path} at {cap}");
    }
}

// T-FIL-02-4
#[test]
fn read_meta_carries_the_window() {
    let b = three_hundred();
    let page = b.run_cap("read_file", r#"{"path":"Design/a.txt"}"#, Some(1024));
    assert_eq!(page.meta("path"), Some(&Value::from("Design/a.txt")));
    assert_eq!(page.meta("first"), Some(&Value::from(1u64)));
    assert_eq!(page.meta("last"), Some(&Value::from(56u64)));
    assert_eq!(page.meta("total"), Some(&Value::from(300u64)));
}

// T-FIL-03-1
#[test]
fn a_1300_byte_line_is_three_display_lines() {
    let content = format!("{}\nb\n", "a".repeat(1300));
    let lens: Vec<usize> = display_lines(&content).iter().map(|l| l.len()).collect();
    assert_eq!(lens, vec![512, 512, 277, 2]);
    assert_eq!(display_starts(&content), vec![1, 4]);
}

// T-FIL-04-4
#[test]
fn binary_extension_is_refused_unopened() {
    let b = bench();
    b.fs.put_bytes("f1", "logo.png", &[0x89, b'P', b'N', b'G']);
    let got = b.run("read_file", r#"{"path":"Design/logo.png"}"#);
    assert_eq!(got.code(), "files.not_text");
    // The size is named as the package's message rule gives it.
    assert_eq!(
        got.text,
        "Design/logo.png is an image (4 bytes); these tools read text."
    );
    assert!(b.fs.opened().is_empty(), "{:?}", b.fs.opened());
}

// T-FIL-05-2
#[test]
fn file_over_64_mib_is_too_large() {
    let b = bench();
    b.fs.put_hollow("f1", "huge.log", 67_108_865);
    let got = b.run("read_file", r#"{"path":"Design/huge.log"}"#);
    assert_eq!(got.code(), "files.too_large");
    assert_eq!(
        got.text,
        "Design/huge.log is 67,108,865 bytes; the limit is 67,108,864. Use search_files to find lines in it."
    );
}

// T-FIL-05-3
#[test]
fn a_folder_path_is_refused_with_is_folder() {
    let b = bench();
    b.fs.put("f1", "icons/home.svg", "<svg/>");
    let got = b.run("read_file", r#"{"path":"Design/icons"}"#);
    assert_eq!(got.code(), "files.is_folder");
    assert_eq!(got.text, "Design/icons is a folder. Use list_dir.");
}

// T-FIL-05-4
#[test]
fn window_and_whole_reads_agree() {
    let mut g = Gen(11);
    let fs = files_common::bench().fs;
    for n in 0..100 {
        let size = g.below(200_001);
        let mut content = String::with_capacity(size);
        while content.len() < size {
            content.push_str(&g.word(700));
            content.push_str(["\n", "\r\n", "\r"][g.below(3)]);
        }
        let name = format!("w{n}.txt");
        fs.put("f1", &name, &content);
        let at = place(&name);
        let whole = poll(fs.open(&at, 4 << 20)).unwrap();
        let all = display_lines(&whole.text);
        let mut first = 1;
        loop {
            let w = poll(fs.read_window(&at, first, usize::MAX, 8192)).unwrap();
            assert_eq!(w.total, all.len(), "{name}");
            if w.count == 0 {
                assert!(first > all.len(), "{name}: empty before the end");
                break;
            }
            assert_eq!(w.first, first, "{name}");
            let want: String = all[first - 1..first - 1 + w.count].concat();
            assert_eq!(w.text, want, "{name} from {first}");
            first += w.count;
        }
    }
}

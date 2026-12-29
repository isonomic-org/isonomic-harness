// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Page text from the node lists a backend hands over: the golden pages,
//! hostile input to the decoder, the controls view and the views
//! `page_read` takes. `UPDATE_PAGES=1 cargo test -p harness-toolkit
//! --test browser_text` rewrites the expected texts.

mod browser_common;

use browser_common::{code_of, text, world};
use harness_core::kits::browser_errors as code;
use harness_toolkit::browser::decode::{decode, MAX_INPUT, MAX_NODES};
use harness_toolkit::browser::text::{controls, render};
use harness_toolkit::browser::Doc;
use std::path::PathBuf;

const NAMES: [&str; 12] = [
    "button",
    "form",
    "long-names",
    "options",
    "states",
    "secret",
    "headings",
    "nested",
    "frames",
    "hidden-frame",
    "many-lines",
    "empty",
];

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/page_nodes")
}

// T-WEB-15-3
#[test]
fn saved_pages_give_their_golden_page_text() {
    let update = std::env::var_os("UPDATE_PAGES").is_some();
    for name in NAMES {
        let json = std::fs::read(dir().join(format!("{name}.json"))).expect("the node list");
        let nodes = decode(&json).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let out = render(&nodes);
        let path = dir().join(format!("{name}.txt"));
        if update {
            std::fs::write(&path, &out).expect("written");
            continue;
        }
        let want = std::fs::read_to_string(&path).expect("the expected text");
        assert_eq!(out, want, "{name}");
    }
    let button = std::fs::read_to_string(dir().join("button.txt")).expect("button.txt");
    assert!(button.contains("- button \"Submit\" [ref=e2]"));
    let secret = std::fs::read_to_string(dir().join("secret.txt")).expect("secret.txt");
    assert!(!secret.contains("hunter2"));
}

/// A small generator, so the cases are the same on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

fn valid_list(r: &mut Rng, n: usize) -> String {
    let nodes: Vec<String> = (0..n)
        .map(|i| {
            format!(
                r#"{{"depth":{},"role":"button","name":"B{}","id":{}}}"#,
                r.below(4),
                r.below(1000),
                i + 1
            )
        })
        .collect();
    format!("[{}]", nodes.join(","))
}

// T-WEB-15-4
#[test]
fn page_script_decoder_survives_hostile_input() {
    let mut r = Rng(13);
    for case in 0..2000 {
        let input: Vec<u8> = match case % 4 {
            0 => {
                let len = if case % 100 == 0 {
                    MAX_INPUT as u64 + 64
                } else {
                    r.below(4096)
                };
                (0..len).map(|_| r.next() as u8).collect()
            }
            1 => {
                let n = 1 + r.below(40) as usize;
                let mut list = valid_list(&mut r, n).into_bytes();
                let at = r.below(list.len() as u64) as usize;
                list[at] = r.next() as u8;
                list
            }
            2 => {
                let deep = "[".repeat(100) + &"]".repeat(100);
                deep.into_bytes()
            }
            _ if case % 200 == 3 => valid_list(&mut r, 30_000).into_bytes(),
            _ => {
                let n = r.below(200) as usize;
                valid_list(&mut r, n).into_bytes()
            }
        };
        match decode(&input) {
            Ok(nodes) => {
                assert!(nodes.len() <= MAX_NODES);
                let text = render(&nodes);
                assert!(text.lines().count() <= 801);
            }
            Err(e) => {
                assert_eq!(e.code, code::FAILED);
                assert_eq!(e.message, "The page could not be read.");
            }
        }
        if input.len() > MAX_INPUT {
            assert!(decode(&input).is_err());
        }
    }
}

// T-WEB-16-1
#[test]
fn controls_view_keeps_headings_and_ref_lines() {
    let page = "- heading \"Cart\" [level=1]\n- text: Two items\n  - link \"Remove\" [ref=e3]\n- button \"Pay\" [ref=e4]\n";
    assert_eq!(
        controls(page),
        "- heading \"Cart\" [level=1]\n  - link \"Remove\" [ref=e3]\n- button \"Pay\" [ref=e4]\n"
    );
    assert_eq!(
        controls("      - link \"Deep\" [ref=e9]\n"),
        "  - link \"Deep\" [ref=e9]\n"
    );
}

// T-WEB-16-2
#[test]
fn unknown_show_is_refused() {
    let w = world();
    w.surface
        .serve("https://shop.example/", Doc::new("Shop").heading("Shop"));
    assert_eq!(
        code_of(&w.run("page_open", &[("url", "https://shop.example/")], "o")),
        None
    );
    let done = w.run("page_read", &[("page", "p1"), ("show", "links")], "r");
    assert_eq!(code_of(&done), Some("tool.input"));
    assert_eq!(text(&done), "show is page, controls, text or console.");
}

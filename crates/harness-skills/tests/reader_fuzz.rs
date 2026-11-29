// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The header reader on input nobody wrote with care: a skill file comes
//! from outside. Seeded and bounded, so it runs with the other tests:
//! whatever the text, reading never panics, and what it returns is inside
//! the limits. (The repository has no coverage-guided fuzz setup yet; see
//! docs/kits-deviations-skills.md.)

use harness_skills::catalog::{read_skill, MAX_SUMMARY_CHARS};
use harness_skills::header::{read, split, HeaderError, MAX_HEADER_BYTES};
use harness_skills::{Root, SkillAt, StoredSkill};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const PIECES: &[&str] = &[
    "---",
    "---\n",
    "\n",
    "\r\n",
    " ",
    "  ",
    "    ",
    "\t",
    ":",
    ": ",
    "- ",
    "-",
    "#",
    " #",
    "|",
    ">",
    "|-",
    ">+",
    "|2",
    "\"",
    "'",
    "''",
    "\\",
    "\\u00e9",
    "\\x4",
    "\\q",
    "[",
    "]",
    "{",
    "}",
    ",",
    "&a",
    "*a",
    "!!str",
    "%",
    "@",
    "`",
    "name",
    "description",
    "license",
    "compatibility",
    "metadata",
    "allowed-tools",
    "isonomic-kits",
    "isonomic-summary",
    "version",
    "name: a",
    "description: d",
    "metadata:\n  k: v",
    "a-b",
    "A",
    "é",
    "e\u{301}",
    "技能",
    "\u{1f4a1}",
    "\u{feff}",
    "\0",
    "\u{7f}",
    "\u{2028}",
    "x",
];

fn random_text(rng: &mut Rng) -> String {
    let mut out = String::new();
    if rng.below(4) > 0 {
        out.push_str("---\n");
    }
    for _ in 0..rng.below(40) {
        out.push_str(PIECES[rng.below(PIECES.len())]);
        if rng.below(3) == 0 {
            out.push('\n');
        }
    }
    if rng.below(3) > 0 {
        out.push_str("\n---\nbody");
    }
    out
}

fn check(text: &str) {
    match read(text) {
        Ok(d) => {
            // The body is a trimmed piece of the input, and the header
            // is bounded.
            assert!(text.contains(d.body) && d.body.trim() == d.body);
            let h = &d.header;
            let fields = [
                &h.name,
                &h.description,
                &h.license,
                &h.compatibility,
                &h.allowed_tools,
            ];
            for f in fields.into_iter().flatten() {
                assert!(f.len() <= MAX_HEADER_BYTES * 2);
            }
            // Checking a header never panics either, with or without a folder.
            let _ = h.problems(None);
            let _ = h.problems(h.name.as_deref());
        }
        Err(HeaderError::Syntax { line, message }) => {
            assert!(line >= 1 && !message.is_empty());
        }
        Err(_) => {}
    }
    // The loader on the same text: a skill, or reasons.
    let stored = StoredSkill {
        at: SkillAt {
            root: Root::Personal,
            folder: "a".into(),
        },
        document: text.to_owned(),
        hash: String::new(),
        pinned: false,
        last_used: None,
    };
    match read_skill(&stored) {
        Ok(s) => {
            assert_eq!(s.name, "a");
            assert!(s.summary.chars().count() <= MAX_SUMMARY_CHARS);
            assert!(!s.summary.contains('\n') && !s.description.contains('\n'));
        }
        Err(r) => assert!(!r.reasons.is_empty()),
    }
}

#[test]
fn random_headers_never_panic_and_stay_bounded() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for _ in 0..30_000 {
        check(&random_text(&mut rng));
    }
}

#[test]
fn valid_headers_with_one_change_never_panic() {
    let base = "---\nname: a\ndescription: \"A skill\"\nlicense: |\n  One\n  Two\nmetadata:\n  isonomic-summary: >-\n    Short\n    words\n  isonomic-kits: files shell\nallowed-tools: one two\n---\nBody\n";
    check(base);
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let chars: Vec<(usize, char)> = base.char_indices().collect();
    for _ in 0..20_000 {
        let (at, c) = chars[rng.below(chars.len())];
        let piece = PIECES[rng.below(PIECES.len())];
        let mut text = String::from(&base[..at]);
        match rng.below(3) {
            0 => text.push_str(piece),
            1 => {
                text.push_str(piece);
                text.push(c);
            }
            _ => {}
        }
        text.push_str(&base[at + c.len_utf8()..]);
        check(&text);
    }
}

#[test]
fn bytes_that_are_not_text_and_huge_headers_are_handled() {
    let mut rng = Rng(0x1234_5678_9abc_def1);
    for _ in 0..5_000 {
        let bytes: Vec<u8> = (0..rng.below(200)).map(|_| rng.next() as u8).collect();
        check(&format!("---\n{}", String::from_utf8_lossy(&bytes)));
    }
    // Depth and length are bounded by the size cap, not by recursion.
    let deep: String = (0..2000)
        .map(|i| format!("{}k:\n", " ".repeat(i % 64)))
        .collect();
    check(&format!("---\n{deep}---\n"));
    let long = format!("---\nname: {}\n---\n", "a".repeat(MAX_HEADER_BYTES * 2));
    assert_eq!(read(&long), Err(HeaderError::TooLarge));
    assert_eq!(split(&"---\n".repeat(3)).unwrap().0, "");
}

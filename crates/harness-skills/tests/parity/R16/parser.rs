// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Parity vectors for reading a header: the cases of R16's reference
//! parser, `skills-ref/tests/test_parser.py` at R16's pinned commit
//! (Apache-2.0; see THIRD-PARTY-NOTICES.md). The documents are R16's, with
//! tool names in `allowed-tools` replaced. The cases about finding
//! `SKILL.md` on disk, in either letter case, are the store's and are not
//! ported. R16's `test_prompt.py` is not ported either: the catalog here
//! follows R1's lines, not R16's markup.

use harness_skills::header::{read, HeaderError, Problem};

// R16: test_valid_frontmatter.
#[test]
fn valid_frontmatter() {
    let d = read(
        "---\nname: my-skill\ndescription: A test skill\n---\n# My Skill\n\nInstructions here.\n",
    );
    let d = d.unwrap();
    assert_eq!(d.header.name.as_deref(), Some("my-skill"));
    assert_eq!(d.header.description.as_deref(), Some("A test skill"));
    assert!(d.body.contains("# My Skill"));
}

// R16: test_missing_frontmatter.
#[test]
fn missing_frontmatter() {
    assert_eq!(read("# No frontmatter here"), Err(HeaderError::Missing));
}

// R16: test_unclosed_frontmatter.
#[test]
fn unclosed_frontmatter() {
    let got = read("---\nname: my-skill\ndescription: A test skill\n");
    assert_eq!(got, Err(HeaderError::Unclosed));
}

// R16: test_invalid_yaml.
#[test]
fn invalid_yaml() {
    let got = read("---\nname: [invalid\ndescription: broken\n---\nBody here\n");
    assert!(matches!(got, Err(HeaderError::Syntax { line: 1, .. })));
}

// R16: test_non_dict_frontmatter.
#[test]
fn non_dict_frontmatter() {
    let got = read("---\n- just\n- a\n- list\n---\nBody\n");
    assert_eq!(got, Err(HeaderError::NotAMapping));
}

// R16: test_read_valid_skill.
#[test]
fn read_valid_skill() {
    let d = read("---\nname: my-skill\ndescription: A test skill\nlicense: MIT\n---\n# My Skill\n");
    let h = d.unwrap().header;
    assert_eq!(h.name.as_deref(), Some("my-skill"));
    assert_eq!(h.description.as_deref(), Some("A test skill"));
    assert_eq!(h.license.as_deref(), Some("MIT"));
}

// R16: test_read_with_metadata. A bare number is read as its text.
#[test]
fn read_with_metadata() {
    let d = read("---\nname: my-skill\ndescription: A test skill\nmetadata:\n  author: Test Author\n  version: 1.0\n---\nBody\n");
    let h = d.unwrap().header;
    assert_eq!(h.meta("author"), Some("Test Author"));
    assert_eq!(h.meta("version"), Some("1.0"));
    assert_eq!(h.metadata.len(), 2);
}

// R16: test_missing_name.
#[test]
fn missing_name() {
    let d = read("---\ndescription: A test skill\n---\nBody\n").unwrap();
    assert_eq!(
        d.header.problems(Some("my-skill")),
        [Problem::Missing("name")]
    );
}

// R16: test_missing_description.
#[test]
fn missing_description() {
    let d = read("---\nname: my-skill\n---\nBody\n").unwrap();
    assert_eq!(
        d.header.problems(Some("my-skill")),
        [Problem::Missing("description")]
    );
}

// R16: test_read_with_allowed_tools.
#[test]
fn read_with_allowed_tools() {
    let d = read("---\nname: my-skill\ndescription: A test skill\nallowed-tools: Shell(sort:*) Shell(count:*)\n---\nBody\n");
    let h = d.unwrap().header;
    assert_eq!(
        h.allowed_tools.as_deref(),
        Some("Shell(sort:*) Shell(count:*)")
    );
}

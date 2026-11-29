// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The header reader against every rule of the skill format (R16), and
//! every valid and invalid example in the format's specification. Where
//! the specification's examples name an outside product or tool, the name
//! is replaced here; the shape of the value is the specification's.

use harness_core::skills::NameProblem;
use harness_skills::header::{read, split, HeaderError, Problem, MAX_HEADER_BYTES};

fn doc(header: &str) -> String {
    format!("---\n{header}\n---\nBody\n")
}

/// The problems of a header in a folder named `folder`.
fn problems(header: &str, folder: &str) -> Vec<Problem> {
    let text = doc(header);
    let d = read(&text).unwrap_or_else(|e| panic!("{header:?}: {e}"));
    d.header.problems(Some(folder))
}

fn name_problems(name: &str) -> Vec<Problem> {
    problems(&format!("name: {name}\ndescription: d"), name.trim())
}

// The specification's "Minimal example".
#[test]
fn the_minimal_example_is_valid() {
    let header =
        "name: skill-name\ndescription: A description of what this skill does and when to use it.";
    assert!(problems(header, "skill-name").is_empty());
}

// The specification's "Example with optional fields".
#[test]
fn the_example_with_optional_fields_is_valid() {
    let text = doc(
        "name: pdf-processing\ndescription: Extract PDF text, fill forms, merge files. Use when handling PDFs.\nlicense: Apache-2.0\nmetadata:\n  author: example-org\n  version: \"1.0\"",
    );
    let d = read(&text).unwrap();
    assert!(d.header.problems(Some("pdf-processing")).is_empty());
    assert_eq!(d.header.license.as_deref(), Some("Apache-2.0"));
    assert_eq!(d.header.meta("author"), Some("example-org"));
    assert_eq!(d.header.meta("version"), Some("1.0"));
    assert_eq!(d.body, "Body");
}

// "name field": the valid and the invalid examples, comments included.
#[test]
fn the_name_examples_are_accepted_or_refused_as_the_specification_says() {
    for ok in ["pdf-processing", "data-analysis", "code-review"] {
        assert!(name_problems(ok).is_empty(), "{ok}");
    }
    let refused = |header: &str, folder: &str| {
        let got = problems(&format!("{header}\ndescription: d"), folder);
        assert_eq!(got.len(), 1, "{header}: {got:?}");
        got[0].clone()
    };
    assert_eq!(
        refused(
            "name: PDF-Processing  # uppercase not allowed",
            "PDF-Processing"
        ),
        Problem::Name(NameProblem::NotLowercase)
    );
    assert_eq!(
        refused("name: -pdf  # cannot start with hyphen", "-pdf"),
        Problem::Name(NameProblem::EdgeHyphen)
    );
    assert_eq!(
        refused(
            "name: pdf--processing  # consecutive hyphens not allowed",
            "pdf--processing"
        ),
        Problem::Name(NameProblem::DoubleHyphen)
    );
}

// "name field": "lowercase letters (a-z), numbers and hyphens only". A
// letter or digit of another script or form is refused, so no two valid
// names read the same: full-width letters, a letter that draws as nothing,
// mathematical letters, a ligature, a superscript digit, a letter of
// another script inside a plain name, an accented letter, and invisible
// joiners and marks. The reference validator is wider here; see
// docs/kits-deviations-skills.md, entries 27 and 28.
#[test]
fn look_alike_names_and_names_of_other_scripts_are_refused() {
    for name in [
        "\u{ff50}\u{ff44}\u{ff46}",
        "pdf\u{3164}",
        "\u{1d429}\u{1d41d}\u{1d41f}",
        "\u{fb01}le",
        "x\u{b2}",
        "p\u{434}f",
        "\u{440}df",
        "caf\u{e9}",
        "cafe\u{301}",
        "pdf\u{200d}",
        "pdf\u{ad}",
        "\u{202e}pdf",
        "\u{6280}\u{80fd}",
        "\u{43d}\u{430}\u{432}\u{44b}\u{43a}",
        "\u{43c}\u{43e}\u{439}-\u{43d}\u{430}\u{432}\u{44b}\u{43a}",
    ] {
        let got = problems(&format!("name: \"{name}\"\ndescription: d"), name);
        assert!(
            got.contains(&Problem::Name(NameProblem::BadCharacter)),
            "{name:?}: {got:?}"
        );
    }
}

// A root's name is not a skill's name: a preset's `[skills] use` reads
// `bundled`, `app` and `personal` as roots.
#[test]
fn the_three_root_names_are_refused_as_skill_names() {
    for name in ["bundled", "app", "personal"] {
        assert_eq!(name_problems(name), [Problem::ReservedName], "{name}");
    }
    assert!(name_problems("apps").is_empty());
}

// "name field": each rule on its own.
#[test]
fn every_name_rule_is_checked() {
    let one = |name: &str| match name_problems(name).as_slice() {
        [Problem::Name(p)] => *p,
        other => panic!("{name}: {other:?}"),
    };
    assert!(name_problems(&"a".repeat(64)).is_empty());
    assert_eq!(one(&"a".repeat(65)), NameProblem::TooLong);
    assert_eq!(one("pdf-"), NameProblem::EdgeHyphen);
    assert_eq!(one("my_skill"), NameProblem::BadCharacter);
    assert_eq!(one("my skill"), NameProblem::BadCharacter);
    assert_eq!(one("my.skill"), NameProblem::BadCharacter);
    assert!(name_problems("a1-b2").is_empty());
    // Empty, and missing.
    assert_eq!(
        problems("name: \"\"\ndescription: d", "x"),
        [Problem::Name(NameProblem::Empty)]
    );
    assert_eq!(problems("description: d", "x"), [Problem::Missing("name")]);
    // "Must match the parent directory name".
    assert_eq!(
        problems("name: correct-name\ndescription: d", "wrong-name"),
        [Problem::FolderMismatch]
    );
}

// "description field": 1-1024 characters; both examples are valid.
#[test]
fn the_description_rules_and_examples() {
    let good = "description: Extracts text and tables from PDF files, fills PDF forms, and merges multiple PDFs. Use when working with PDF documents or when the user mentions PDFs, forms, or document extraction.";
    let poor = "description: Helps with PDFs.";
    for d in [good, poor] {
        assert!(problems(&format!("name: pdf\n{d}"), "pdf").is_empty());
    }
    let with = |d: &str| problems(&format!("name: pdf\ndescription: {d}"), "pdf");
    assert!(with(&"x".repeat(1024)).is_empty());
    // Characters, not bytes.
    assert!(with(&"é".repeat(1024)).is_empty());
    assert_eq!(with(&"x".repeat(1025)), [Problem::DescriptionTooLong]);
    assert_eq!(with("\"\""), [Problem::EmptyDescription]);
    assert_eq!(with(""), [Problem::EmptyDescription]);
    assert_eq!(with("\"   \""), [Problem::EmptyDescription]);
    assert_eq!(
        problems("name: pdf", "pdf"),
        [Problem::Missing("description")]
    );
}

// "license field": the example.
#[test]
fn the_license_example_is_valid() {
    let text = doc("name: s\ndescription: d\nlicense: Proprietary. LICENSE.txt has complete terms");
    let d = read(&text).unwrap();
    assert!(d.header.problems(Some("s")).is_empty());
    assert_eq!(
        d.header.license.as_deref(),
        Some("Proprietary. LICENSE.txt has complete terms")
    );
}

// "compatibility field": 1-500 characters; the three examples, with the
// products and tools the specification names replaced by what they are.
#[test]
fn the_compatibility_rules_and_examples() {
    let with = |c: &str| problems(&format!("name: s\ndescription: d\ncompatibility: {c}"), "s");
    for ok in [
        "Designed for one agent app (or similar products)",
        "Requires a version tool, a container tool, a filter, and access to the internet",
        "Requires an interpreter 3.14+ and a package tool",
    ] {
        assert!(with(ok).is_empty(), "{ok}");
    }
    assert!(with(&"x".repeat(500)).is_empty());
    assert_eq!(with(&"x".repeat(501)), [Problem::CompatibilityTooLong]);
    assert_eq!(with("\"\""), [Problem::EmptyCompatibility]);
}

// "metadata field": a map from text keys to text values.
#[test]
fn the_metadata_rules_and_example() {
    let text = doc("name: s\ndescription: d\nmetadata:\n  author: example-org\n  version: \"1.0\"");
    let d = read(&text).unwrap();
    assert!(d.header.problems(Some("s")).is_empty());
    assert_eq!(d.header.metadata.len(), 2);
    // An empty mapping is fine; text in its place is not.
    assert!(problems("name: s\ndescription: d\nmetadata:", "s").is_empty());
    assert_eq!(
        problems("name: s\ndescription: d\nmetadata: words", "s"),
        [Problem::WrongKind("metadata")]
    );
    // A mapping where text belongs.
    assert_eq!(
        problems("name:\n  a: b\ndescription: d", "s"),
        [Problem::WrongKind("name")]
    );
    // A value under a metadata key must be text.
    let nested = doc("name: s\ndescription: d\nmetadata:\n  a:\n    b: c");
    assert!(matches!(read(&nested), Err(HeaderError::Syntax { .. })));
}

// "allowed-tools field": the example (its tool names replaced). It is
// read as text and nothing else.
#[test]
fn the_allowed_tools_example_is_read_as_text() {
    let text = doc("name: s\ndescription: d\nallowed-tools: Shell(sort:*) Shell(count:*) Read");
    let d = read(&text).unwrap();
    assert!(d.header.problems(Some("s")).is_empty());
    assert_eq!(
        d.header.allowed_tools.as_deref(),
        Some("Shell(sort:*) Shell(count:*) Read")
    );
}

// Only the six fields of the table.
#[test]
fn fields_the_format_does_not_have_are_refused() {
    assert_eq!(
        problems("name: s\ndescription: d\nzeta: 1\nalpha: 2", "s"),
        [Problem::UnexpectedFields(vec![
            "alpha".into(),
            "zeta".into()
        ])]
    );
}

// "must contain YAML frontmatter followed by Markdown content".
#[test]
fn the_header_must_open_and_close() {
    assert_eq!(read("# No header"), Err(HeaderError::Missing));
    assert_eq!(read(""), Err(HeaderError::Missing));
    assert_eq!(
        read("---\nname: s\ndescription: d\n"),
        Err(HeaderError::Unclosed)
    );
    assert_eq!(read("---\n---\nBody"), Err(HeaderError::NotAMapping));
    assert_eq!(read("---\n- a\n- b\n---\n"), Err(HeaderError::NotAMapping));
    assert_eq!(
        read("---\njust words\n---\n"),
        Err(HeaderError::NotAMapping)
    );
    // A byte order mark and CRLF line ends are taken.
    let d = read("\u{feff}---\r\nname: s\r\ndescription: d\r\n---\r\nBody\r\n").unwrap();
    assert!(d.header.problems(Some("s")).is_empty());
    assert_eq!(d.body, "Body");
    // The header ends at the next `---` line that is not indented; one
    // in the body does not matter. An indented one is text: inside a
    // block it does not end the header, and it cannot open one.
    let (head, body) = split("---\nname: s\n---  \nx\n---\ny").unwrap();
    assert_eq!((head, body), ("name: s\n", "x\n---\ny"));
    let d = read("---\nname: s\ndescription: |\n  one\n  ---\n  two\n---\nBody").unwrap();
    assert_eq!(d.header.description.as_deref(), Some("one\n---\ntwo"));
    assert_eq!(d.body, "Body");
    assert_eq!(read("  ---\nname: s\n---\n"), Err(HeaderError::Missing));
}

#[test]
fn the_header_is_bounded() {
    let big = format!(
        "---\nname: s\ndescription: {}\n---\n",
        "x".repeat(MAX_HEADER_BYTES)
    );
    assert_eq!(read(&big), Err(HeaderError::TooLarge));
    let endless = format!("---\n{}", "a: b\n".repeat(MAX_HEADER_BYTES));
    assert_eq!(read(&endless), Err(HeaderError::TooLarge));
}

// The values a header may write: plain, quoted, block, folded.
#[test]
fn values_are_read_as_text() {
    let text = doc(concat!(
        "name: 'it''s'\n",
        "description: \"a \\\"b\\\" \\u00e9\\n\"  # note\n",
        "license: >-\n  folded\n  text\n\n  next\n",
        "compatibility: |\n  kept\n   lines\n",
        "allowed-tools: plain # comment\n",
        "metadata:\n  k: v: w\n  long: one\n    two\n",
    ));
    let h = read(&text).unwrap().header;
    assert_eq!(h.name.as_deref(), Some("it's"));
    assert_eq!(h.description.as_deref(), Some("a \"b\" é"));
    assert_eq!(h.license.as_deref(), Some("folded text\nnext"));
    assert_eq!(h.compatibility.as_deref(), Some("kept\n lines"));
    assert_eq!(h.allowed_tools.as_deref(), Some("plain"));
    assert_eq!(h.meta("k"), Some("v: w"));
    assert_eq!(h.meta("long"), Some("one two"));
}

// What the reader refuses, as the reference validator's strict reader does.
#[test]
fn what_is_not_in_the_format_is_refused() {
    for header in [
        "name: [a, b]",
        "name: {a: b}",
        "name: &anchor s",
        "name: *alias",
        "name: !!str s",
        "name: s\nname: t",
        "name: s\n\tdescription: d",
        "name: s\n  description: d\nlicense: x\n   compatibility: y",
        "name: \"open",
        "name: \"a\" b",
        "name: \"\\q\"",
        "name: \"\\x+1\"",
        "name: \"\\u-001\"",
        "name: s\ndescription:\n  - a\n  - b",
        "name: s\nmetadata:\n  - a",
        "\"name\": s",
        "name: | text",
        "name: s\nwords without a key",
    ] {
        let text = doc(header);
        let got = read(&text);
        assert!(
            matches!(got, Err(HeaderError::Syntax { .. })),
            "{header:?}: {got:?}"
        );
    }
    // The error names the line.
    let e = read(&doc("name: s\ndescription: d\nlicense: [x")).unwrap_err();
    assert_eq!(
        e.to_string(),
        "header line 3: flow collections are not part of the skill format"
    );
}

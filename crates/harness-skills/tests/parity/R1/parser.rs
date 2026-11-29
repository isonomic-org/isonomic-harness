// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Parity vectors for reading a header: the cases of R1's
//! `codex-rs/skills/src/parser_tests.rs` at R1's pinned commit (Apache-2.0;
//! see THIRD-PARTY-NOTICES.md). The headers are R1's, with a company's and
//! a package's name replaced by neutral text of the same shape. Where R1
//! and the format (R16) disagree the format wins, and the case says so:
//! R1 takes fields the format does not have, makes up a missing name and
//! tidies a bad one; here those are problems.

use harness_core::skills::NameProblem;
use harness_skills::catalog::single_line;
use harness_skills::header::{read, HeaderError, Problem};

// R1: parses_repairs_and_sanitizes_frontmatter. A value with `: ` in it
// is read as text, as R1's repair has it. R1 squeezes the name's spaces;
// here the name is read as written and refused, as the format says.
#[test]
fn a_value_with_a_colon_is_text_and_a_name_is_not_tidied() {
    let d = read("---\nname:  deploy  service\ndescription: Build for A: B\nmetadata:\n  short-description:  Deploy   safely\n---\n");
    let h = d.unwrap().header;
    assert_eq!(h.description.as_deref(), Some("Build for A: B"));
    assert_eq!(h.name.as_deref(), Some("deploy  service"));
    assert!(h
        .problems(None)
        .contains(&Problem::Name(NameProblem::BadCharacter)));
    // The catalog's one-line rule is R1's.
    let short = h.meta("short-description").unwrap();
    assert_eq!(single_line(short), "Deploy safely");
}

// R1: uses_default_name_and_requires_description. R1 falls back to a
// name from the folder; the format requires the field.
#[test]
fn a_missing_name_is_not_made_up_and_a_description_is_required() {
    let d = read("---\ndescription: Demo skill\n---\n").unwrap();
    assert_eq!(d.header.problems(Some("demo")), [Problem::Missing("name")]);
    let d = read("---\nname: demo\n---\n").unwrap();
    assert_eq!(
        d.header.problems(Some("demo")),
        [Problem::Missing("description")]
    );
}

// R1: repairs_short_descriptions_containing_colons_and_apostrophes.
#[test]
fn colons_and_apostrophes_in_a_plain_value() {
    let d = read("---\nname: short\ndescription: Short skill\nmetadata:\n  short-description: What's included: builds and tests\n---\n");
    let h = d.unwrap().header;
    assert!(h.problems(Some("short")).is_empty());
    assert_eq!(
        h.meta("short-description"),
        Some("What's included: builds and tests")
    );
}

// R1: repairs_unrecognized_frontmatter_fields_that_need_quotes. R1 skips
// fields it does not know, whatever they hold. Here a plain value is read
// and the field is a problem, and a flow list is not read at all.
#[test]
fn fields_the_format_does_not_have_are_problems() {
    let d = read("---\nname: unknown\ndescription: Unknown fields\nargument-hint: <duration: e.g. 7d, 2w>\n---\n");
    assert_eq!(
        d.unwrap().header.problems(Some("unknown")),
        [Problem::UnexpectedFields(vec!["argument-hint".into()])]
    );
    let d = read("---\nname: unknown\ndescription: Unknown fields\nargument-hint: <duration: e.g. 7d, 2w>\ntags: [next,@scope/pkg]\n---\n");
    assert!(matches!(d, Err(HeaderError::Syntax { line: 4, .. })));
}

// R1: preserves_block_scalar_bodies_while_repairing_other_fields.
#[test]
fn a_block_of_text_is_kept() {
    let d = read("---\nname: block\ndescription: |-\n  Build for A: B\nargument-hint: <duration: e.g. 7d>\n---\n");
    let h = d.unwrap().header;
    assert_eq!(h.description.as_deref(), Some("Build for A: B"));
    assert_eq!(h.unexpected, ["argument-hint"]);
}

// R1: preserves_overlong_descriptions_and_short_descriptions. Reading
// cuts nothing; the format's length rule is a problem reported after.
#[test]
fn reading_does_not_cut_long_values() {
    let description = "\u{1f4a1}".repeat(1025);
    let short = "x".repeat(1025);
    let doc = format!(
        "---\nname: long\ndescription: {description}\nmetadata:\n  short-description: {short}\n---\n"
    );
    let h = read(&doc).unwrap().header;
    assert_eq!(h.description.as_deref(), Some(description.as_str()));
    assert_eq!(h.meta("short-description"), Some(short.as_str()));
    assert_eq!(h.problems(Some("long")), [Problem::DescriptionTooLong]);
}

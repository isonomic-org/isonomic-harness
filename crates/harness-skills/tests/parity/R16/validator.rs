// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Parity vectors for the format's rules: the cases of R16's reference
//! validator, `skills-ref/tests/test_validator.py` at R16's pinned commit
//! (Apache-2.0; see THIRD-PARTY-NOTICES.md). Each skill folder and
//! `SKILL.md` is R16's; tool names in `allowed-tools` and the language in
//! the compatibility note are replaced, since this repository names no
//! outside tool. Three cases about the disk (a path that does not exist, a
//! path that is not a folder, a folder with no `SKILL.md`) are the store's
//! and are not ported: this crate has no I/O.
//!
//! Four cases are left out because this crate refuses what they accept:
//! `test_i18n_chinese_name`, `test_i18n_russian_name_with_hyphens`,
//! `test_i18n_russian_lowercase_valid` and `test_nfkc_normalization`. R16's
//! validator takes letters of any script and folds compatibility forms
//! before it checks; R16's specification says a name holds only `a` to
//! `z`, digits and hyphens. This crate follows the specification's text
//! (docs/kits-deviations-skills.md, entries 27 and 28), and
//! `tests/format.rs` shows the names of those four cases refused.

use harness_core::skills::NameProblem;
use harness_skills::header::{read, Problem};

/// R16's `validate(skill_dir)` for a folder holding this `SKILL.md`.
fn validate(folder: &str, document: &str) -> Vec<Problem> {
    let d = read(document).unwrap_or_else(|e| panic!("{e}"));
    d.header.problems(Some(folder))
}

fn skill(name: &str, extra: &str) -> String {
    format!("---\nname: {name}\ndescription: A test skill\n{extra}---\nBody\n")
}

// R16: test_valid_skill.
#[test]
fn valid_skill() {
    let doc = "---\nname: my-skill\ndescription: A test skill\n---\n# My Skill\n";
    assert!(validate("my-skill", doc).is_empty());
}

// R16: test_invalid_name_uppercase.
#[test]
fn invalid_name_uppercase() {
    let got = validate("MySkill", &skill("MySkill", ""));
    assert!(got.contains(&Problem::Name(NameProblem::NotLowercase)));
}

// R16: test_name_too_long.
#[test]
fn name_too_long() {
    let long = "a".repeat(70);
    let got = validate(&long, &skill(&long, ""));
    assert!(got.contains(&Problem::Name(NameProblem::TooLong)));
}

// R16: test_name_leading_hyphen.
#[test]
fn name_leading_hyphen() {
    let got = validate("-my-skill", &skill("-my-skill", ""));
    assert!(got.contains(&Problem::Name(NameProblem::EdgeHyphen)));
}

// R16: test_name_consecutive_hyphens.
#[test]
fn name_consecutive_hyphens() {
    let got = validate("my--skill", &skill("my--skill", ""));
    assert!(got.contains(&Problem::Name(NameProblem::DoubleHyphen)));
}

// R16: test_name_invalid_characters.
#[test]
fn name_invalid_characters() {
    let got = validate("my_skill", &skill("my_skill", ""));
    assert!(got.contains(&Problem::Name(NameProblem::BadCharacter)));
}

// R16: test_name_directory_mismatch.
#[test]
fn name_directory_mismatch() {
    let got = validate("wrong-name", &skill("correct-name", ""));
    assert!(got.contains(&Problem::FolderMismatch));
}

// R16: test_unexpected_fields.
#[test]
fn unexpected_fields() {
    let got = validate(
        "my-skill",
        &skill("my-skill", "unknown_field: should not be here\n"),
    );
    assert_eq!(
        got,
        [Problem::UnexpectedFields(vec!["unknown_field".into()])]
    );
}

// R16: test_valid_with_all_fields.
#[test]
fn valid_with_all_fields() {
    let doc = skill("my-skill", "license: MIT\nmetadata:\n  author: Test\n");
    assert!(validate("my-skill", &doc).is_empty());
}

// R16: test_allowed_tools_accepted.
#[test]
fn allowed_tools_accepted() {
    let doc = skill("my-skill", "allowed-tools: Shell(sort:*) Shell(count:*)\n");
    assert!(validate("my-skill", &doc).is_empty());
}

// R16: test_i18n_russian_uppercase_rejected.
#[test]
fn i18n_russian_uppercase_rejected() {
    let got = validate("НАВЫК", &skill("НАВЫК", ""));
    assert!(got.contains(&Problem::Name(NameProblem::NotLowercase)));
}

// R16: test_description_too_long.
#[test]
fn description_too_long() {
    let doc = format!(
        "---\nname: my-skill\ndescription: {}\n---\nBody\n",
        "x".repeat(1100)
    );
    assert_eq!(validate("my-skill", &doc), [Problem::DescriptionTooLong]);
}

// R16: test_valid_compatibility.
#[test]
fn valid_compatibility() {
    let doc = skill("my-skill", "compatibility: Requires an interpreter 3.11+\n");
    assert!(validate("my-skill", &doc).is_empty());
}

// R16: test_compatibility_too_long.
#[test]
fn compatibility_too_long() {
    let doc = skill("my-skill", &format!("compatibility: {}\n", "x".repeat(550)));
    assert_eq!(validate("my-skill", &doc), [Problem::CompatibilityTooLong]);
}

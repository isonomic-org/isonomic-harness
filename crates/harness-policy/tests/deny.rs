// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Deny rules: the pattern match, the first hit, and the limits.

use harness_core::access::{DenyRule, Subjects};
use harness_policy::deny::*;

fn listed(items: &[&str]) -> Subjects {
    Subjects::Listed(items.iter().map(|s| s.to_string()).collect())
}

#[test]
fn glob_table() {
    let rows: [(&str, &str, bool); 40] = [
        ("*", "", true),
        ("*", "anything at all", true),
        ("", "", true),
        ("", "a", false),
        ("a", "a", true),
        ("a", "A", true),
        ("A", "a", true),
        ("a", "ab", false),
        ("ab", "a", false),
        ("?", "a", true),
        ("?", "", false),
        ("?", "ab", false),
        ("??", "ab", true),
        ("a?c", "abc", true),
        ("a?c", "ac", false),
        ("a*", "a", true),
        ("a*", "abc", true),
        ("*c", "abc", true),
        ("*c", "abd", false),
        ("a*c", "ac", true),
        ("a*c", "abbbc", true),
        ("a*c", "abbbd", false),
        ("a*b*c", "aXbYc", true),
        ("a*b*c", "aXcYb", false),
        ("**", "x", true),
        ("*?", "", false),
        ("*?", "x", true),
        ("git push*", "git push origin main", true),
        ("git push*", "git pushx", true),
        ("git push*", "git pull", false),
        ("git push*", "echo git push", false),
        ("*git push*", "echo git push", true),
        ("Design/secret/*", "Design/secret/a.txt", true),
        ("Design/secret/*", "design/SECRET/b", true),
        ("Design/secret/*", "Design/secrets/a", false),
        ("*.env", "Design/app/.env", true),
        ("*.env", "Design/app/.envrc", false),
        ("example.org/*", "example.org/a/b", true),
        ("example.org/*", "www.example.org/a", false),
        ("ÉTÉ*", "été 2026", true),
    ];
    for (pattern, text, want) in rows {
        assert_eq!(glob(pattern, text), want, "{pattern:?} on {text:?}");
    }
}

#[test]
fn glob_is_bounded() {
    let pattern = "*a*a*a*a*a*a*a*a*b";
    let text = "a".repeat(2_000);
    assert!(!glob(pattern, &text));
}

// T-PRM-05-1
#[test]
fn deny_glob_matches_each_split_command() {
    let rules = [DenyRule::new("run_command", "git push*")];
    let subjects = listed(&["make", "git push origin main"]);
    assert_eq!(
        check(&rules, "run_command", &subjects),
        Some(DenyHit::Rule("git push*".into()))
    );
    assert_eq!(check(&rules, "write_file", &subjects), None);
    assert_eq!(check(&rules, "run_command", &listed(&["make"])), None);
}

// T-PRM-05-3
#[test]
fn unsplittable_command_is_denied_when_a_rule_exists() {
    let rules = [DenyRule::new("run_command", "rm *")];
    let hit = check(&rules, "run_command", &Subjects::Unreadable).unwrap();
    assert_eq!(hit.code(), "policy.unreadable");
    assert_eq!(
        hit.text(),
        "A rule limits this tool and the command could not be read completely, so it was not run."
    );
    // No rule for the tool: nothing to refuse.
    assert_eq!(check(&rules, "read_file", &Subjects::Unreadable), None);
}

#[test]
fn the_first_rule_wins_and_a_star_tool_names_every_tool() {
    let rules = [
        DenyRule::new("*", "*/private/*"),
        DenyRule::new("write_file", "*"),
    ];
    let hit = check(&rules, "read_file", &listed(&["Design/private/x"]));
    assert_eq!(hit, Some(DenyHit::Rule("*/private/*".into())));
    assert_eq!(hit.unwrap().text(), "A rule forbids this: */private/*");
    let all = check(&rules, "write_file", &listed(&[]));
    assert_eq!(all.unwrap().code(), "policy.denied");
    assert!(blocked(&rules, "write_file"));
    assert!(!blocked(&rules, "read_file"));
}

#[test]
fn rule_limits() {
    assert_eq!(validate(&[DenyRule::new("run_command", "rm *")]), Ok(()));
    let many = vec![DenyRule::new("*", "x"); 65];
    assert_eq!(
        validate(&many).unwrap_err(),
        "too many deny rules (the limit is 64)"
    );
    let pattern = "a deny pattern must have 1 to 200 characters";
    for bad in ["", &"x".repeat(201), "a\u{202E}b"] {
        assert_eq!(validate(&[DenyRule::new("t", bad)]).unwrap_err(), pattern);
    }
    for bad in ["", "Run", "run-command", &"a".repeat(65)] {
        let got = validate(&[DenyRule::new(bad, "x")]);
        assert_eq!(got.unwrap_err(), "a deny rule names no tool");
    }
}

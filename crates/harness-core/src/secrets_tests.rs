// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const W: &str = WITHHELD;

/// Each row: the text, what it becomes, and how many were withheld.
fn rows() -> Vec<(String, String, u32)> {
    let k20 = "a".repeat(20);
    let k19 = "a".repeat(19);
    let mut rows: Vec<(String, String, u32)> = Vec::new();
    let mut row = |from: String, to: String, n: u32| rows.push((from, to, n));
    // Keys of a known shape.
    for p in PREFIXES {
        row(format!("key {p}{k20} end"), format!("key {W} end"), 1);
    }
    row(format!("sk-{k19}"), format!("sk-{k19}"), 0);
    row(format!("ask-{k20}"), format!("ask-{k20}"), 0);
    row(format!("9sk-{k20}"), format!("9sk-{k20}"), 0);
    row(format!("(sk-{k20})"), format!("({W})"), 1);
    row(format!("sk-{k20}.sk-{k20}"), format!("{W}.{W}"), 2);
    row(format!("sk-{k20}-_x9"), W.to_owned(), 1);
    // Assigned values.
    row("API_KEY=abcd1234efgh".into(), format!("API_KEY={W}"), 1);
    row(
        "password: hunter2hunter2".into(),
        format!("password: {W}"),
        1,
    );
    row(
        "DB_PASSWORD='longvalue99'".into(),
        format!("DB_PASSWORD='{W}'"),
        1,
    );
    row(
        "token=\"abcdefgh\" rest".into(),
        format!("token=\"{W}\" rest"),
        1,
    );
    row(
        "\"client_secret\": \"zzzzzzzzzz\"".into(),
        format!("\"client_secret\": \"{W}\""),
        1,
    );
    row(
        "my_credential:  12345678".into(),
        format!("my_credential:  {W}"),
        1,
    );
    row("API_KEY=short".into(), "API_KEY=short".into(), 0);
    row(
        "API_KEY=$API_KEY_FROM_ENV".into(),
        "API_KEY=$API_KEY_FROM_ENV".into(),
        0,
    );
    row(
        "SECRET_FILE=/run/secrets/x".into(),
        "SECRET_FILE=/run/secrets/x".into(),
        0,
    );
    row(
        "TOKEN=~/tokens/file1".into(),
        "TOKEN=~/tokens/file1".into(),
        0,
    );
    row(
        "key=<your key here>".into(),
        "key=<your key here>".into(),
        0,
    );
    row(
        "KEY=[redacted-by-you]".into(),
        "KEY=[redacted-by-you]".into(),
        0,
    );
    row(
        "USERNAME=someone_long".into(),
        "USERNAME=someone_long".into(),
        0,
    );
    row(
        "monkey = bananas_all_day".into(),
        "monkey = bananas_all_day".into(),
        0,
    );
    row(
        format!("{}KEY=abcdefgh123", "N".repeat(62)),
        format!("{}KEY=abcdefgh123", "N".repeat(62)),
        0,
    );
    row(
        "a TOKEN: abcdefghij and PASSWD=qwertyuiop".into(),
        format!("a TOKEN: {W} and PASSWD={W}"),
        2,
    );
    // Private key blocks.
    row(
        "x\n-----BEGIN RSA PRIVATE KEY-----\nMIIE\nabcd\n-----END RSA PRIVATE KEY-----\ny".into(),
        format!("x\n{W}\ny"),
        1,
    );
    row(
        "-----BEGIN OPENSSH PRIVATE KEY-----\nb3Bl\nno end".into(),
        W.to_owned(),
        1,
    );
    row(
        "-----BEGIN PUBLIC KEY-----\nMIIB\n-----END PUBLIC KEY-----".into(),
        "-----BEGIN PUBLIC KEY-----\nMIIB\n-----END PUBLIC KEY-----".into(),
        0,
    );
    // Plain text.
    row(
        "nothing secret here".into(),
        "nothing secret here".into(),
        0,
    );
    row(String::new(), String::new(), 0);
    row("é sk- ü".into(), "é sk- ü".into(), 0);
    rows
}

// T-PRM-21-1
#[test]
fn every_row_is_withheld_as_written() {
    let rows = rows();
    assert!(rows.len() >= 40, "{}", rows.len());
    for (from, to, n) in rows {
        assert_eq!(redact(&from), (to, n), "{from:?}");
    }
}

// T-PRM-21-2
#[test]
fn a_block_without_its_end_runs_at_most_200_lines_and_long_lines_are_cut() {
    let mut text = String::from("-----BEGIN EC PRIVATE KEY-----\n");
    for _ in 0..250 {
        text.push_str("abcd\n");
    }
    text.push_str("after");
    let (out, n) = redact(&text);
    assert_eq!(n, 1);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], W);
    assert_eq!(
        lines.len(),
        1 + 50 + 1,
        "200 lines were taken with the block"
    );
    let long = format!("{} sk-{}", "x".repeat(LINE_SCAN_MAX), "a".repeat(30));
    assert_eq!(redact(&long).1, 0, "past the scanned part");
    let near = format!("{}sk-{}", " ".repeat(10), "a".repeat(30));
    assert_eq!(redact(&near).1, 1);
}

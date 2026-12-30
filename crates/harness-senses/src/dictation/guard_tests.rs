// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

// T-DIC-25-1
#[test]
fn guard_accepts_rewrite_and_rejects_answer() {
    let input = "so um the meeting moved to tomorrow at 3 with Ana";
    let terms = ["Ana".to_owned()];
    let a = "The meeting moved to tomorrow at 3 with Ana.";
    let b = "Sure! I have updated your calendar.";
    assert_eq!(guard(input, a, &terms, 0), Ok(()));
    assert_eq!(guard(input, b, &terms, 0), Err(PolishFail::Number));
    assert_eq!(guard(input, "", &terms, 0), Err(PolishFail::Blank));
    let framed = format!("{OPEN}\n{a}\n{CLOSE}");
    assert_eq!(guard(input, &framed, &terms, 0), Err(PolishFail::Delimiter));
    assert_eq!(
        guard(input, &a.repeat(3), &terms, 0),
        Err(PolishFail::Length)
    );
    let lost = "The meeting moved to tomorrow at 3 with Anna.";
    assert_eq!(guard(input, lost, &terms, 0), Err(PolishFail::Term));
    let other = "Their gathering shifted until later at 3 beside Ana.";
    assert_eq!(guard(input, other, &terms, 0), Err(PolishFail::Overlap));
    // Tokens: each exactly once, no other.
    assert_eq!(
        guard("send it to {{1}} now", "Send it to {{1}} now.", &[], 1),
        Ok(())
    );
    assert_eq!(
        guard("send {{1}} now", "Send {{1}} {{1}} now.", &[], 1),
        Err(PolishFail::Term)
    );
    assert_eq!(
        guard("send {{1}} now", "Send {{1}} {{3}}", &[], 1),
        Err(PolishFail::Term)
    );
    assert_eq!(words::STOP_WORDS.split_whitespace().count(), 120);
}

// T-DIC-25-2
#[test]
fn clean_reply_strips_think_block_and_zero_width() {
    assert_eq!(
        clean_reply("<think>fix punctuation</think>\n\u{200B}Hello there."),
        "Hello there."
    );
    assert_eq!(clean_reply("  Hi\u{feff} "), "Hi");
    assert_eq!(clean_reply("<think>never closed"), "");
}

#[test]
fn request_and_estimate() {
    let r = request_text(Some("Mail"), Some("text area"), "Hi {{1}}");
    assert_eq!(
        r,
        "App: Mail. Field: text area.\n<dictation>\nHi {{1}}\n</dictation>"
    );
    assert_eq!(
        request_text(None, None, "x"),
        "<dictation>\nx\n</dictation>"
    );
    assert_eq!(
        estimate_ms(40, 48, Some(400_000), Some(40_000)),
        Some(1_300)
    );
    assert_eq!(estimate_ms(40, 48, Some(13_000), Some(3_000)), Some(19_076));
    assert_eq!(estimate_ms(40, 48, None, Some(3_000)), None);
}

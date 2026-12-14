// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! JSON Lines generations: the header rule, round trips of generated logs,
//! and the line a decode error names.

use harness_core::*;
use harness_log::*;

/// A small seeded generator for test loops.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = (self.0)
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }

    fn below(&mut self, bound: u32) -> u32 {
        self.next() % bound.max(1)
    }
}

/// Characters a generated text is made of: plain, escaped and wide.
const ALPHABET: &[&str] = &[
    "a", "Z", " ", "7", "\"", "\\", "\n", "\t", "/", "é", "日", "ع", "🙂", "\u{7f}", "{", "]",
];

fn text(g: &mut Lcg) -> String {
    let len = g.below(24);
    let mut s = String::new();
    for _ in 0..len {
        s.push_str(ALPHABET[g.below(ALPHABET.len() as u32) as usize]);
    }
    s
}

/// One event line of session `ses_1` at `seq`, of a kind `g` picks.
fn line(g: &mut Lcg, seq: Seq) -> String {
    let head = format!(
        r#""session":"ses_1","seq":{seq},"at":{},"turn":"trn_1""#,
        1_000 + seq
    );
    let t = serde_json::to_string(&text(g)).unwrap();
    let body = match g.below(7) {
        0 => format!(r#""type":"user","content":[{{"type":"text","text":{t}}}]"#),
        1 => format!(
            r#""step":"stp_1","type":"assistant","content":[{{"type":"text","text":{t}}}],"stop":"end","stream":[[0,3,{seq}]]"#
        ),
        2 => format!(
            r#""step":"stp_1","type":"tool.call","call":"cal_{seq}","tool":"search","kind":"engine","input":{{"q":{t},"n":{}}}"#,
            g.below(100)
        ),
        3 => format!(
            r#""step":"stp_1","type":"tool.result","call":"cal_{seq}","outcome":"ok","content":[{{"type":"text","text":{t}}}]"#
        ),
        4 => format!(r#""type":"system","origin":"notice","text":{t}"#),
        // A wait the server asked for: an item of revision 2.
        5 => format!(
            r#""step":"stp_1","type":"attempt","outcome":"error","error":{{"code":"model.rate_limited","message":{t},"transient":true,"retry_after_ms":{}}},"will_retry":true"#,
            g.below(10_000)
        ),
        // A type of a later revision, kept as it is.
        _ => format!(r#""type":"future.kind","note":{t},"n":{}"#, g.below(9)),
    };
    format!("{{{head},{body}}}")
}

// T-RUN-28-1
#[test]
fn jsonl_round_trip() {
    let mut g = Lcg(1);
    for case in 0..200 {
        let count = 1 + g.below(200) as Seq;
        let events: Vec<SessionEvent> = (1..=count)
            .map(|seq| serde_json::from_str(&line(&mut g, seq)).unwrap())
            .collect();
        let text = encode(&events);
        let decoded = decode(&text).unwrap_or_else(|e| panic!("seed 1 case {case}: {e}"));
        assert_eq!(decoded.events, events, "seed 1 case {case}");
        assert_eq!(decoded.written_version, 1, "seed 1 case {case}");
        let header: LogHeader = serde_json::from_str(text.lines().next().unwrap()).unwrap();
        assert_eq!(header.version, 1, "seed 1 case {case}");
        assert_eq!(header, LogHeader::for_events(&events), "seed 1 case {case}");
        assert_eq!(encode(&decoded.events), text, "seed 1 case {case}");
    }
}

// RUN-28
#[test]
fn the_header_names_the_lowest_revision_that_covers() {
    let plain: SessionEvent = serde_json::from_str(
        r#"{"session":"ses_1","seq":1,"at":1,"type":"system","origin":"notice","text":"Hi"}"#,
    )
    .unwrap();
    let header = |events: &[SessionEvent]| encode(events).lines().next().unwrap().to_owned();
    let one = r#"{"format":"isonomic.session-log","version":1,"revision":1}"#;
    assert_eq!(header(&[]), one);
    assert_eq!(header(std::slice::from_ref(&plain)), one);
    let later: SessionEvent =
        serde_json::from_str(r#"{"session":"ses_1","seq":2,"at":1,"type":"future.kind"}"#).unwrap();
    let two = r#"{"format":"isonomic.session-log","version":1,"revision":2}"#;
    assert_eq!(header(&[plain, later]), two);
    // A reader takes either revision.
    for h in [one, two] {
        assert_eq!(decode(&format!("{h}\n")).unwrap().events, Vec::new());
    }
}

// T-RUN-28-3
#[test]
fn bad_line_names_its_number() {
    let mut g = Lcg(1);
    let mut text = format!(
        "{}\n",
        r#"{"format":"isonomic.session-log","version":1,"revision":1}"#
    );
    for seq in 1..=15 {
        text.push_str(&line(&mut g, seq));
        text.push('\n');
    }
    text.push_str("{not json\n");
    text.push_str(&line(&mut g, 16));
    text.push('\n');
    assert_eq!(text.lines().nth(16), Some("{not json"));
    match decode(&text) {
        Err(LogError::Line { line, .. }) => assert_eq!(line, 17),
        other => panic!("{other:?}"),
    }
    let shown = decode(&text).unwrap_err().to_string();
    assert!(shown.starts_with("line 17: "), "{shown}");
}

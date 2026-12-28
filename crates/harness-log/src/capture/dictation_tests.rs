// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use harness_core::capture::DeliveryOutcome;

/// Events from `(seq, at, turn, payload)`, the payload as a log line has it.
fn log(lines: &[(Seq, Millis, Option<&str>, &str)]) -> Vec<SessionEvent> {
    let one = |(seq, at, turn, payload): &(Seq, Millis, Option<&str>, &str)| {
        let turn = turn.map_or(String::new(), |t| format!(",\"turn\":\"{t}\""));
        let line = format!("{{\"session\":\"ses_1\",\"seq\":{seq},\"at\":{at}{turn},{payload}}}");
        serde_json::from_str(&line).unwrap_or_else(|e| panic!("{line}: {e}"))
    };
    lines.iter().map(one).collect()
}

fn start(id: &str, kind: &str) -> String {
    format!(
        "\"type\":\"capture.start\",\"capture\":\"{id}\",\"kind\":\"{kind}\",\
         \"sources\":[\"mic\"],\"by\":{{\"scope\":\"shell\"}}"
    )
}

fn end(id: &str, reason: &str, extra: &str) -> String {
    format!(
        "\"type\":\"capture.end\",\"capture\":\"{id}\",\"reason\":\"{reason}\",\
         \"duration_ms\":2000,\"speech_ms\":0,\"segments\":1{extra}"
    )
}

fn delivered(id: &str, outcome: &str, text: &str) -> String {
    format!(
        "\"type\":\"capture.delivered\",\"capture\":\"{id}\",\"outcome\":\"{outcome}\",\
         \"text\":\"{text}\""
    )
}

#[test]
fn rows_are_oldest_first_with_the_newest_delivery() {
    let events = log(&[
        (1, 100, None, &start("cap_1", "dictation")),
        (2, 150, None, &start("cap_2", "meeting")),
        (3, 2_100, None, &end("cap_1", "stopped", "")),
        (4, 2_200, None, &delivered("cap_1", "kept", "hello")),
        (5, 9_000, None, &delivered("cap_1", "inserted", "hello")),
        (
            6,
            9_500,
            None,
            "\"type\":\"capture.redacted\",\"capture\":\"cap_1\"",
        ),
    ]);
    let rows = dictations(&events);
    assert_eq!(rows.len(), 1, "only dictations");
    let row = &rows[0];
    assert_eq!(
        (row.started_at, row.ended_at, row.duration_ms),
        (100, Some(2_100), 2_000)
    );
    assert_eq!(row.delivered_at, Some(2_200));
    let newest = row.delivered.as_ref().unwrap();
    assert_eq!(newest.outcome, DeliveryOutcome::Inserted);
    assert!(row.redacted);
}

#[test]
fn unfinished_are_ended_with_text_and_no_delivery() {
    let events = log(&[
        (1, 0, None, &start("cap_1", "dictation")),
        (2, 1, None, &end("cap_1", "limit", "")),
        (3, 2, None, &start("cap_2", "dictation")),
        (4, 3, None, &end("cap_2", "cancelled", "")),
        (5, 4, None, &start("cap_3", "dictation")),
        (
            6,
            5,
            None,
            &end("cap_3", "stopped", ",\"empty\":\"no_speech\""),
        ),
        (7, 6, None, &start("cap_4", "dictation")),
        (8, 7, None, &end("cap_4", "stopped", "")),
        (9, 8, None, &delivered("cap_4", "inserted", "x")),
        (10, 9, None, &start("cap_5", "voice_input")),
        (11, 10, None, &end("cap_5", "stopped", "")),
    ]);
    assert_eq!(unfinished(&events), [CaptureId::from("cap_1")]);
}

#[test]
fn a_redaction_empties_every_text_of_the_capture_and_its_turn() {
    let id = CaptureId::from("cap_1");
    let events = log(&[
        (1, 0, None, &start("cap_1", "dictation")),
        (2, 1, None, "\"type\":\"transcript\",\"capture\":\"cap_1\",\"n\":1,\"source\":\"mic\",\"start_ms\":0,\"end_ms\":900,\"text\":\"secret plan\",\"said\":\"secret plan\""),
        (3, 2, Some("trn_1"), "\"type\":\"turn.start\",\"cause\":\"capture\",\"capture\":\"cap_1\",\"fresh\":true"),
        (4, 3, Some("trn_1"), "\"type\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"<dictation>secret plan</dictation>\"}]"),
        (5, 4, Some("trn_1"), "\"type\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"Secret plan.\"}],\"stop\":\"end\",\"stream\":[[0,12,5]]"),
        (6, 5, None, &delivered("cap_1", "inserted", "Secret plan.")),
        (7, 6, Some("trn_2"), "\"type\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"keep me\"}]"),
    ]);
    let written = redaction(&events, &id);
    let seqs: Vec<Seq> = written.iter().map(|e| e.seq).collect();
    assert_eq!(seqs, [2, 4, 5, 6]);
    for new in &written {
        let old = &events[new.seq as usize - 1];
        assert_eq!(
            (new.at, new.event.type_name()),
            (old.at, old.event.type_name())
        );
    }
    let text = serde_json::to_string(&written).unwrap();
    assert!(!text.to_lowercase().contains("secret"), "{text}");
    assert!(!text.contains("keep me"));
}

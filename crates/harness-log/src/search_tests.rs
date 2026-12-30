// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn ws(list: &[&str]) -> Vec<String> {
    list.iter().map(|w| (*w).to_owned()).collect()
}

fn ev(event: Event) -> SessionEvent {
    SessionEvent {
        session: SessionId::from("ses_1"),
        seq: 1,
        at: 0,
        turn: None,
        step: None,
        event,
    }
}

// T-MEM-16-2
#[test]
fn query_word_matches_whole_words_only() {
    let text = "the braid pattern uses AI tools";
    assert!(matches(text, &ws(&["ai"])));
    assert!(!matches(text, &ws(&["brai"])));
    // Every word, in one text; marks and case are folded.
    assert!(!matches(text, &ws(&["ai", "kestrel"])));
    assert!(matches("Un CAFÉ crème", &ws(&["cafe"])));
    // A word of an unspaced script matches inside a run.
    assert!(matches("今日は東京で会議", &ws(&["東京"])));
    assert_eq!(occurrences("ai and AI", &ws(&["ai"])), 2);
}

// T-MEM-16-3
#[test]
fn passage_is_cut_to_300_bytes_around_first_match() {
    let mut text = "lorem ipsum ".repeat(50);
    text.truncate(600);
    text.push_str("migration ");
    while text.len() < 1_000 {
        text.push_str("dolor sit é ");
    }
    let p = passage(&text, &ws(&["migration"]), PASSAGE);
    assert!(p.len() <= 300, "{}", p.len());
    assert!(p.contains("migration"));
    assert!(p.starts_with("...") && p.ends_with("..."), "{p}");
    // Short text is whole, and line breaks become spaces.
    assert_eq!(
        passage("a\nmigration", &ws(&["migration"]), 300),
        "a migration"
    );
}

// T-MEM-19-1
#[test]
fn only_person_and_reply_text_is_searchable() {
    let user = ev(Event::User(User {
        content: vec![Block::text("find kestrel")],
    }));
    let reply = Assistant {
        content: vec![
            Block::Reasoning {
                text: "hidden thought".into(),
                elapsed_ms: None,
            },
            Block::text("a kestrel"),
        ],
        stop: StopReason::End,
        stream: Vec::new(),
        usage: None,
        continues: None,
    };
    let assistant = ev(Event::Assistant(reply));
    let reply_step = Some(&Purpose::Reply);
    let by_person = Some(&Cause::User);
    let found = searchable_text(&user, None, by_person);
    assert_eq!(found, Some((Speaker::You, "find kestrel".into())));
    // A user event the host composed (another cause) is not.
    assert_eq!(searchable_text(&user, None, Some(&Cause::Wake)), None);
    let found = searchable_text(&assistant, reply_step, by_person).unwrap();
    assert_eq!(found, (Speaker::Assistant, "a kestrel".into()));
    // A summary step's reply is not.
    let summary = Some(&Purpose::Summary);
    assert_eq!(searchable_text(&assistant, summary, by_person), None);
    let system = ev(Event::System(System {
        untrusted: false,
        origin: SystemOrigin::Context,
        text: "kestrel".into(),
        context: None,
        memory: Vec::new(),
        memory_policy: None,
        memory_layout: None,
    }));
    assert_eq!(searchable_text(&system, reply_step, by_person), None);
}

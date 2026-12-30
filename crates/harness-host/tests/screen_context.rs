// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screen in a turn's context: when a glance is taken, who may ask
//! for one, its deadline, what the log keeps and what a failure leaves.

mod computer_bench;
mod screen_bench;

use computer_bench::*;
use harness_core::*;
use harness_host::*;
use screen_bench::*;

/// Every request the model was sent, as one text.
fn sent(b: &Bench) -> String {
    let seen = b.m.model.requests.lock().unwrap().clone();
    format!("{:?}", seen.iter().map(|r| &r.messages).collect::<Vec<_>>())
}

#[test]
fn glance_taken_only_when_every_condition_holds() {
    // T-LIV-01-2
    let b = screen_bench();
    let s = b.create("on_ask");
    send(&b, &s, true);
    send(&b, &s, false);
    assert_eq!(b.desk.glances(), 1);
    let all = contexts(&b, &s);
    let with: Vec<bool> = all
        .iter()
        .map(|c| c.context.as_ref().is_some_and(|x| x.screen.is_some()))
        .collect();
    assert_eq!(
        with,
        vec![true, false],
        "only the flagged turn has the screen"
    );
    let first = notes(&b, &s).remove(0);
    assert_eq!(first.app, "Notes");
    assert!(first.text.is_empty(), "the record keeps no window text");
    assert!(sent(&b).contains("Shopping"));
}

#[test]
fn screen_flag_from_a_view_is_ignored() {
    // T-LIV-01-3
    let b = screen_bench();
    let s = b.create("on_ask");
    let v = view(&b);
    send_as(&b, &v, &s, true).unwrap();
    assert_eq!(b.desk.glances(), 0);
    let skipped = last_context(&b, &s).screen_skipped;
    assert_eq!(skipped.as_deref(), Some("caller"));
}

#[test]
fn queued_input_keeps_the_glance_from_send_time() {
    // T-LIV-01-4
    let b = screen_bench();
    let s = b.create("on_ask");
    b.desk
        .show(app(NOTES, "Notes"), "Draft A", &["text \"one\""]);
    b.m.model
        .calls(&[("screen_act", r#"{"action":"focus","text":"Mail"}"#)]);
    b.m.model.text("Done.");
    b.say(&s);
    assert!(!b.asked(&s).is_empty(), "the running turn waits on a card");
    b.m.model.text("Seen.");
    let input = Input {
        content: vec![Block::text("And this?")],
        screen: true,
        ..Input::default()
    };
    b.m.block_on(b.m.host.send(&b.a, &s, input)).unwrap();
    b.desk
        .show(app(NOTES, "Notes"), "Draft B", &["text \"two\""]);
    b.decide(&s, DecisionInput::Deny);
    b.m.run();
    let note = notes(&b, &s).pop().expect("the queued turn has the screen");
    assert_eq!(note.window, "Draft A");
    let last = b.m.model.requests.lock().unwrap().last().cloned().unwrap();
    let text = format!("{:?}", last.messages);
    assert!(
        text.contains("Draft A") && !text.contains("Draft B"),
        "{text}"
    );
}

#[test]
fn glance_deadline_is_500_ms() {
    // T-LIV-02-3
    let b = with_desk(scene().glance_delay(800));
    let s = b.create("on_ask");
    b.m.model.text("Seen.");
    let input = Input {
        content: vec![Block::text("What is this?")],
        screen: true,
        ..Input::default()
    };
    let host = b.m.host.clone();
    let (a, id) = (b.a.clone(), s.clone());
    b.m.spawner.spawn(Box::pin(async move {
        let _ = host.send(&a, &id, input).await;
    }));
    b.m.run();
    b.m.advance(500);
    b.m.run();
    let context = last_context(&b, &s);
    assert_eq!(context.screen_failed.as_deref(), Some("senses.timeout"));
    assert!(context.screen.is_none());
    let text = sent(&b);
    assert!(
        text.contains("The screen could not be read: timed out."),
        "{text}"
    );
    assert!(!text.contains("Shopping"));
}

#[test]
fn full_text_again_after_compaction() {
    // T-LIV-05-3
    let b = screen_bench();
    let small = screen_preset("small", "on_ask")
        + "[compaction]\nbudget_tokens = 2000\nkeep_turns = 1\nsummaries = \"on\"\n";
    b.m.block_on(b.m.host.put_preset(&b.a, small)).unwrap();
    let s = b.create("small");
    let words: String = (0..620)
        .map(|i| format!("w{} ", i * 7_919 % 10_007))
        .collect();
    b.m.model.text(&words);
    let input = Input {
        content: vec![Block::text("What is this?")],
        screen: true,
        ..Input::default()
    };
    b.m.block_on(b.m.host.send(&b.a, &s, input)).unwrap();
    b.m.run();
    send(&b, &s, false);
    let compacted = b.m.host.compact_session(&b.a, &s);
    b.m.block_on(compacted).unwrap();
    b.m.model
        .text_on(scripted::SUMMARY, "Goal: the list. Done: read.");
    send(&b, &s, true);
    let last = notes(&b, &s).pop().unwrap();
    assert!(!last.unchanged, "the summary dropped the first part");
    let req = b.m.model.requests.lock().unwrap().last().cloned().unwrap();
    assert!(format!("{:?}", req.messages).contains("Milk"));
}

#[test]
fn planted_key_never_reaches_the_log() {
    // T-LIV-07-3
    let key = "sk-abcdefghijklmnop1234";
    let b = with_desk(scene().plant(NOTES, key));
    let s = b.create("on_ask");
    send(&b, &s, true);
    let log = serde_json::to_string(&b.m.log(&s)).unwrap();
    assert_eq!(log.matches(key).count(), 0);
    assert_eq!(audit_text(&b).matches(key).count(), 0);
    assert!(!sent(&b).contains(key), "the model never sees the key");
    assert_eq!(notes(&b, &s)[0].redacted, 1, "{}", sent(&b));
}

#[test]
fn failed_glance_sets_no_flag() {
    // T-LIV-08-3
    let b = with_desk(scene().absent());
    let s = b.create("on_ask");
    send(&b, &s, true);
    let context = last_context(&b, &s);
    assert!(context.screen.is_none());
    assert!(context.screen_failed.is_some());
    assert!(sent(&b).contains("The screen could not be read"));
    let seen = b.m.model.requests.lock().unwrap().clone();
    let tagged = seen
        .iter()
        .any(|r| r.privacy.contains(&PrivacyTag::ContainsScreen));
    assert!(!tagged, "a failed glance adds no screen and no flag");
}

#[test]
fn no_desktop_call_when_screen_context_is_off() {
    // T-LIV-30-2
    let b = screen_bench();
    let s = b.create("off");
    let before = b.desk.calls("*");
    for _ in 0..100 {
        send(&b, &s, true);
    }
    assert_eq!(b.desk.calls("*"), before);
    assert_eq!(b.desk.glances(), 0);
}

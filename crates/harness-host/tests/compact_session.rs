// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `compact_session`: who may ask, when it is refused, and that the next
//! reply starts with the compaction.

use harness_core::*;
use harness_host::*;

fn say(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

/// `n` words that do not repeat as a loop would.
fn varied(n: usize) -> String {
    let words = (0..n).map(|i| format!("w{} ", i * 7_919 % 10_007));
    words.collect()
}

fn create(m: &MemoryHost, a: &Caller) -> SessionId {
    let test = PresetId::from("test");
    let made = m.host.create_session(a, &test, CreateOptions::default());
    m.block_on(made).unwrap()
}

/// One finished turn whose reply has `words` words.
fn turn(m: &MemoryHost, a: &Caller, s: &SessionId, words: usize) {
    m.model.text(&varied(words));
    m.block_on(m.host.send(a, s, say("Go on."))).unwrap();
    m.run();
}

#[test]
fn compact_session_refusals() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let other = m.caller(&m.app_token("notes", AppKind::FirstParty));
    let third = m.caller(&m.app_token("chat", AppKind::ThirdParty));
    let shell = m.caller(&m.shell_token());
    let ask = |who: &Caller, s: &SessionId| m.block_on(m.host.compact_session(who, s));

    // One completed turn: nothing to gain.
    let one = create(&m, &a);
    turn(&m, &a, &one, 600);
    assert_eq!(ask(&a, &one), Err(HostError::NothingToCompact));
    assert_eq!(ask(&shell, &one), Err(HostError::NothingToCompact));

    // A running turn.
    let busy = create(&m, &a);
    m.model.hang(vec![]);
    m.block_on(m.host.send(&a, &busy, say("Hello."))).unwrap();
    assert_eq!(ask(&a, &busy), Err(HostError::Busy));

    // Not the owner, not first-party, not there.
    assert_eq!(ask(&other, &one), Err(HostError::NotFound));
    assert_eq!(ask(&third, &one), Err(HostError::Unauthorized));
    let gone = SessionId::from("ses_gone");
    assert_eq!(ask(&a, &gone), Err(HostError::NotFound));
}

#[test]
fn an_asked_compaction_runs_before_the_next_reply() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = create(&m, &a);
    turn(&m, &a, &s, 620);
    turn(&m, &a, &s, 1);
    let compactions = || {
        let log = m.log(&s);
        let of = |e: &&SessionEvent| matches!(e.event, Event::Compacted(_));
        log.iter().filter(of).count()
    };
    assert_eq!(compactions(), 0);
    let len = m.log(&s).len();
    let said = m.block_on(m.host.compact_session(&a, &s)).unwrap();
    assert!(said.tokens_expected < said.tokens_now, "{said:?}");
    assert_eq!(m.log(&s).len(), len, "nothing is written yet");
    m.model
        .text_on(scripted::SUMMARY, "Goal: words. Done: some.");
    turn(&m, &a, &s, 1);
    assert_eq!(compactions(), 1);
    // Done once.
    turn(&m, &a, &s, 1);
    assert_eq!(compactions(), 1);
}

/// The sixteenth message waits, the seventeenth is told so.
#[test]
fn a_full_queue_is_busy() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = create(&m, &a);
    m.model.hang(vec![]);
    m.block_on(m.host.send(&a, &s, say("First."))).unwrap();
    for i in 0..runtime::INBOX_MAX {
        let sent = m.block_on(m.host.send(&a, &s, say(&format!("{i}"))));
        assert_eq!(sent, Ok(Accepted { queued: true }));
    }
    let late = m.block_on(m.host.send(&a, &s, say("Late.")));
    assert_eq!(late, Err(HostError::Busy));
    // Continuing says why in words, as before.
    let again = m.block_on(m.host.continue_reply(&a, &s));
    let running = HostError::ContinueRefused("A turn is running.".into());
    assert_eq!(again, Err(running));
}

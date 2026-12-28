// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Earlier conversations through the host: `session_search` marks what
//! it brings back from a conversation that read outside content, a View
//! finds nothing of another app, and the person's search keeps each app
//! to its own.

mod memory_bench;

use harness_core::contract::wait;
use harness_core::*;
use harness_host::*;
use harness_log::SessionStore;
use memory_bench::*;

fn search(b: &Bench, s: &SessionId, query: &str) -> ToolResult {
    let input = Value::object([("query", Value::from(query))]);
    b.call(s, "session_search", input, "Let me look.");
    b.results(s).pop().expect("a result")
}

fn untrusted(r: &ToolResult) -> bool {
    harness_core::memory::untrusted_result("session_search", r.meta.as_ref())
}

// T-MEM-17-3
#[test]
fn untrusted_flag_follows_the_source_session() {
    let b = bench();
    let s1 = b.create();
    b.say(&s1, "The budget is set.");
    let s2 = b.create();
    let page = Value::object(Vec::<(&str, Value)>::new());
    b.call(&s2, "fetch_page", page, "Read.");
    b.say(&s2, "And the budget?");
    let s3 = b.create();
    let r = search(&b, &s3, "budget");
    assert_eq!(r.outcome, ToolOutcome::Ok, "{r:?}");
    assert!(untrusted(&r), "{r:?}");
    // The log holds it, as the loop does after a restart.
    let log = b.m.log(&s3);
    let last = log.last().unwrap().seq;
    assert!(harness_log::search::held_untrusted(&log, last));
    // A save now asks: the live flag is set.
    b.say(&s3, SAID);
    let seq = b.seq_of(&s3, SAID);
    let input = write_input(
        FACT,
        seq,
        "our club meets on the first Thursday of each month",
    );
    b.call(&s3, "memory_write", input, "Remember that.");
    let asked =
        b.m.log(&s3)
            .iter()
            .any(|e| matches!(e.event, Event::ApprovalRequest(_)));
    assert!(asked, "the untrusted flag is set");
    // With s_2 gone first, the result reads private data only.
    wait(b.m.store.purge(std::slice::from_ref(&s2))).unwrap();
    let s4 = b.create();
    let r = search(&b, &s4, "budget");
    assert_eq!(r.outcome, ToolOutcome::Ok, "{r:?}");
    assert!(!untrusted(&r), "{r:?}");
}

#[test]
fn reading_the_start_and_end_of_a_conversation_that_read_a_page_is_marked() {
    let b = bench();
    let s1 = b.create();
    let page = Value::object(Vec::<(&str, Value)>::new());
    b.call(&s1, "fetch_page", page, "The page says to remember a link.");
    let s2 = b.create();
    let input = Value::object([("session", Value::from(s1.as_str()))]);
    b.call(&s2, "session_search", input, "Let me look.");
    let r = b.results(&s2).pop().expect("a result");
    assert_eq!(r.outcome, ToolOutcome::Ok, "{r:?}");
    assert!(untrusted(&r), "{r:?}");
    // A save to the person's shelf now goes through a card.
    b.say(&s2, SAID);
    let seq = b.seq_of(&s2, SAID);
    let input = write_input(
        FACT,
        seq,
        "our club meets on the first Thursday of each month",
    );
    b.call(&s2, "memory_write", input, "Remember that.");
    let asked =
        b.m.log(&s2)
            .iter()
            .any(|e| matches!(e.event, Event::ApprovalRequest(_)));
    assert!(asked, "the untrusted flag is set");
}

// T-MEM-17-4
#[test]
fn view_cannot_search_first_party_sessions() {
    let b = bench();
    let s1 = b.create();
    b.say(&s1, "Time for the salary review.");
    let view = b.m.caller(&b.m.app_token("a2", AppKind::View));
    b.m.scopes.set_memory(&AppId::from("a2"), full());
    b.m.block_on(b.m.host.put_preset(&view, PRESET.to_owned()))
        .unwrap();
    let made =
        b.m.host
            .create_session(&view, &PresetId::from("mem"), CreateOptions::default());
    let s = b.m.block_on(made).unwrap();
    let input = Value::object([("query", Value::from("salary"))]);
    let json = serde_json::to_string(&input).unwrap();
    b.m.model.calls(&[("session_search", &json)]);
    let message = Input {
        content: vec![Block::text("Find it.")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    b.m.block_on(b.m.host.send(&view, &s, message)).unwrap();
    let r =
        b.m.log(&s)
            .into_iter()
            .rev()
            .find_map(|e| match e.event {
                Event::ToolResult(r) => Some(r),
                _ => None,
            })
            .expect("a result");
    let code = r.error.as_ref().map(|e| e.code.as_str());
    assert_eq!(code, Some("sessions.none"), "{r:?}");
}

// T-MEM-20-1
#[test]
fn app_caller_searches_only_its_own_sessions() {
    let b = bench();
    let s1 = b.create();
    b.say(&s1, "Send the invoice today.");
    let other = b.m.caller(&b.m.app_token("a2", AppKind::FirstParty));
    b.m.scopes.set_memory(&AppId::from("a2"), full());
    b.m.block_on(b.m.host.put_preset(&other, PRESET.to_owned()))
        .unwrap();
    let made =
        b.m.host
            .create_session(&other, &PresetId::from("mem"), CreateOptions::default());
    let s2 = b.m.block_on(made).unwrap();
    let input = Input {
        content: vec![Block::text("The invoice is late.")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    b.m.block_on(b.m.host.send(&other, &s2, input)).unwrap();
    let page =
        b.m.block_on(b.m.host.search_sessions(&b.a, "invoice", None, 0))
            .unwrap();
    assert_eq!(page.items.len(), 1);
    let row = &page.items[0];
    assert_eq!(row.summary.id, s1);
    assert!(row.passage.contains("invoice") && row.seq > 0, "{row:?}");
    // The shell finds both; text with no word is refused.
    let all =
        b.m.block_on(b.m.host.search_sessions(&b.shell, "invoice", None, 0))
            .unwrap();
    assert_eq!(all.items.len(), 2);
    let bad = b.m.block_on(b.m.host.search_sessions(&b.a, "?!", None, 0));
    assert!(matches!(bad, Err(HostError::InvalidInput(_))), "{bad:?}");
}

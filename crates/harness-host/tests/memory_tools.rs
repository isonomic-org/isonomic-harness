// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The memory tools through the host: what is offered, a write on the
//! person's words with its `memory` event after the result, the refusals
//! in the rules' order (none quoting the value), the ask once untrusted
//! content is in the session, memory in the next session's context, the
//! switch, and the audit.

mod memory_bench;

use harness_core::*;
use harness_host::*;
use harness_memory::contract::wait;
use harness_memory::{MemoryKind, Origin, Place};
use memory_bench::*;

#[test]
fn a_write_on_the_persons_words_is_saved_and_recorded_after_its_result() {
    let b = bench();
    let (s, reference) = saved(&b);
    assert!(b.offered().iter().any(|t| t == "memory_write"));
    let seq = b.seq_of(&s, SAID);
    let events = b.memory_events(&s);
    assert_eq!(
        events,
        vec![MemoryEvent {
            op: MemoryOp::Created,
            reference: reference.clone(),
            scope: MemoryScope::User,
            evidence_seq: Some(seq),
        }]
    );
    // The memory event comes right after its result.
    let log = b.m.log(&s);
    let at = log.iter().position(|e| matches!(e.event, Event::Memory(_)));
    let before = &log[at.unwrap() - 1].event;
    assert!(matches!(before, Event::ToolResult(_)), "{before:?}");
    let kept = wait(b.m.memory.get(&reference)).expect("kept");
    assert_eq!(kept.text, FACT);
    assert_eq!(kept.place, Place::user());
    assert_eq!(kept.origin, Origin::Model);
    assert_eq!(kept.kind, MemoryKind::Fact);
    assert_eq!(kept.source.map(|x| (x.session, x.seq)), Some((s, seq)));
}

#[test]
fn the_same_words_again_are_already_kept_and_replaces_revises() {
    let b = bench();
    let (s, first) = saved(&b);
    let seq = b.seq_of(&s, SAID);
    let input = write_input(&FACT.to_uppercase(), seq, "first Thursday");
    b.call(&s, "memory_write", input, "Remember it again.");
    let r = b.results(&s).pop().unwrap();
    assert_eq!(all_text(&r), format!("Already kept as {}.", first.id));
    assert_eq!(b.memory_events(&s).len(), 1);
    let input = Value::object([
        (
            "text",
            Value::from("The book club meets on the first Thursday, at six."),
        ),
        ("quote", Value::from("first Thursday")),
        ("replaces", Value::from(first.id.as_str())),
    ]);
    b.call(&s, "memory_write", input, "It is at six.");
    let r = b.results(&s).pop().unwrap();
    assert_eq!(all_text(&r), format!("Revised {} (revision 2).", first.id));
    let events = b.memory_events(&s);
    assert_eq!(events.len(), 2);
    assert_eq!(events[1].op, MemoryOp::Revised);
    assert_eq!(events[1].reference.id, first.id);
    assert_eq!(events[1].reference.revision, 2);
}

#[test]
fn refusals_name_the_reason_and_never_the_value() {
    let b = bench();
    let s = b.create();
    let card = "My card is 4111 1111 1111 1111.";
    b.say(&s, card);
    let seq = b.seq_of(&s, card);
    let cases = [
        // No evidence at all.
        (
            Value::object([("text", Value::from(FACT))]),
            "memory.no_evidence",
        ),
        // Words the person did not say.
        (
            write_input(FACT, seq, "meets on Fridays"),
            "memory.no_evidence",
        ),
        // A card number.
        (
            write_input("Card 4111 1111 1111 1111", seq, "4111 1111 1111 1111"),
            "memory.never_store",
        ),
    ];
    for (input, want) in cases {
        b.call(&s, "memory_write", input, "Remember it.");
        let r = b.results(&s).pop().unwrap();
        assert_eq!(code(&r), Some(want), "{r:?}");
        assert!(!all_text(&r).contains("4111"), "{r:?}");
    }
    assert!(b.memory_events(&s).is_empty());
    assert!(b.m.memory.is_empty());
}

#[test]
fn a_sensitive_memory_is_saved_only_on_an_explicit_request_and_flagged() {
    let b = bench();
    let s = b.create();
    let told = "I was diagnosed with diabetes last year.";
    b.say(&s, told);
    let seq = b.seq_of(&s, told);
    let input = write_input("Has diabetes.", seq, "diagnosed with diabetes");
    b.call(&s, "memory_write", input, "Noted?");
    let r = b.results(&s).pop().unwrap();
    assert_eq!(code(&r), Some("memory.sensitive"), "{r:?}");
    assert!(!all_text(&r).contains("diabetes"), "{r:?}");
    let asked = "Please remember that I have diabetes.";
    b.say(&s, asked);
    let seq = b.seq_of(&s, asked);
    let input = write_input("Has diabetes.", seq, asked);
    b.call(&s, "memory_write", input, "Thanks.");
    let r = b.results(&s).pop().unwrap();
    assert_eq!(r.outcome, ToolOutcome::Ok, "{r:?}");
    let kept = wait(b.m.memory.list(&Place::user()));
    assert_eq!(kept.len(), 1);
    assert!(kept[0].sensitive);
}

#[test]
fn after_untrusted_content_a_change_asks_and_only_a_yes_saves() {
    let b = bench();
    let s = b.create();
    b.say(&s, SAID);
    let seq = b.seq_of(&s, SAID);
    b.call(&s, "fetch_page", Value::object::<&str>([]), "Look it up.");
    for (answer, saves) in [
        (DecisionInput::Text("maybe".into()), false),
        (DecisionInput::Allow, true),
    ] {
        let input = write_input(FACT, seq, "first Thursday of each month");
        b.call(&s, "memory_write", input, "Remember it.");
        let req =
            b.m.log(&s)
                .into_iter()
                .rev()
                .find_map(|e| match e.event {
                    Event::ApprovalRequest(r) => Some(r),
                    _ => None,
                })
                .expect("the write asks");
        assert_eq!(req.rule, ApprovalRule::Grant);
        assert_eq!(req.remember, Some(Remember::Once));
        let t = b.m.user_action(&b.shell, &s, &req.approval);
        let decided =
            b.m.host
                .decide_approval(&b.shell, &s, &req.approval, answer, None, Some(t));
        b.m.block_on(decided).unwrap();
        assert_eq!(!b.m.memory.is_empty(), saves);
    }
    // The audit keeps no memory text, not even the approval's.
    let audit = b.m.block_on(b.m.host.activity(&b.shell, None)).unwrap();
    assert!(audit.iter().any(|r| r.kind == "memory"), "{audit:?}");
    for r in &audit {
        assert!(!r.detail.contains("Thursday"), "{r:?}");
    }
}

#[test]
fn the_next_session_has_the_memory_in_its_context_as_notes() {
    let b = bench();
    let (_, reference) = saved(&b);
    let s = b.create();
    b.m.model.requests.lock().unwrap().clear();
    b.say(&s, "What do you know about my week?");
    let ctx = b.m.log(&s).into_iter().find_map(|e| match e.event {
        Event::System(x) if x.origin == SystemOrigin::Context => Some(x),
        _ => None,
    });
    let ctx = ctx.expect("a context record");
    assert_eq!(ctx.memory, vec![reference]);
    assert_eq!(ctx.memory_policy, Some(MemoryPolicy::Used));
    let start = b.m.log(&s).into_iter().find_map(|e| match e.event {
        Event::StepStart(x) => Some(x),
        _ => None,
    });
    assert_eq!(start.unwrap().memory_policy, Some(MemoryPolicy::Used));
    let reqs = b.m.model.requests.lock().unwrap();
    let json = String::from_utf8(reqs[0].bytes()).unwrap();
    // The block's heading, then one line per entry (MEM-07.5).
    assert!(json.contains(harness_core::memory::BLOCK_HEADING), "{json}");
    assert!(json.contains(&format!("\\n- {FACT}")), "{json}");
    assert_eq!(reqs[0].privacy, vec![PrivacyTag::ContainsMemory]);
}

#[test]
fn memory_off_offers_no_tool_and_stops_every_read_and_write() {
    let b = bench();
    let (s, _) = saved(&b);
    b.m.scopes.set_memory(&AppId::from("chat"), None);
    // The running session: its context says off, no memory reaches the
    // request (only the model's own call still holds its words), and a
    // write is refused.
    b.m.model.requests.lock().unwrap().clear();
    b.say(&s, "Anything else?");
    {
        let reqs = b.m.model.requests.lock().unwrap();
        let json = String::from_utf8(reqs[0].bytes()).unwrap();
        assert!(!json.contains("<user_notes>"), "{json}");
        assert!(reqs[0].privacy.is_empty());
    }
    let seq = b.seq_of(&s, SAID);
    b.call(
        &s,
        "memory_write",
        write_input(FACT, seq, "first Thursday"),
        "Again.",
    );
    let r = b.results(&s).pop().unwrap();
    assert_eq!(code(&r), Some("memory.off"), "{r:?}");
    // A new session is offered none of the tools.
    let fresh = b.create();
    b.say(&fresh, "Hi");
    assert!(!b.offered().iter().any(|t| t.starts_with("memory_")));
    let ctx = b.m.log(&fresh).into_iter().find_map(|e| match e.event {
        Event::System(x) if x.origin == SystemOrigin::Context => Some(x),
        _ => None,
    });
    assert_eq!(ctx.unwrap().memory_policy, Some(MemoryPolicy::Off));
}

#[test]
fn search_and_forget_stay_within_what_the_app_may_reach() {
    let b = bench();
    let (s, reference) = saved(&b);
    // Another app's memory is not found, and its id answers not found.
    let other = wait(b.m.memory.save(harness_memory::Write::new(
        Place::app("docs", None),
        "The book club is in the docs app too.",
        0,
    )))
    .unwrap()
    .memory;
    let q = Value::object([("query", Value::from("book club"))]);
    b.call(&s, "memory_search", q, "Find it.");
    let r = b.results(&s).pop().unwrap();
    let refs: Vec<MemoryRef> = r
        .content
        .iter()
        .filter_map(|c| match c {
            Block::MemoryRef(m) => Some(m.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(refs, vec![reference.clone()]);
    let forget = |id: &MemoryId| {
        let input = Value::object([("id", Value::from(id.as_str()))]);
        b.call(&s, "memory_forget", input, "Forget it.");
        b.results(&s).pop().unwrap()
    };
    let r = forget(&other.reference.id);
    assert_eq!(code(&r), Some("memory.not_found"), "{r:?}");
    let r = forget(&reference.id);
    assert_eq!(r.outcome, ToolOutcome::Ok, "{r:?}");
    let last = b.memory_events(&s).pop().unwrap();
    assert_eq!(last.op, MemoryOp::Deleted);
    assert_eq!(last.reference, reference);
    assert_eq!(last.evidence_seq, None);
    assert!(wait(b.m.memory.get(&reference)).is_none());
    assert!(wait(b.m.memory.get(&other.reference)).is_some());
}

#[test]
fn a_view_never_reads_the_users_memory() {
    let b = bench();
    saved(&b);
    let v = b.m.caller(&b.m.app_token("card", AppKind::View));
    b.m.scopes.set_memory(&AppId::from("card"), full());
    b.m.block_on(b.m.host.put_preset(&v, PRESET.to_owned()))
        .unwrap();
    let made =
        b.m.host
            .create_session(&v, &PresetId::from("mem"), CreateOptions::default());
    let s = b.m.block_on(made).unwrap();
    b.m.model.requests.lock().unwrap().clear();
    let input = Input {
        content: vec![Block::text("Hi")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    b.m.block_on(b.m.host.send(&v, &s, input)).unwrap();
    let reqs = b.m.model.requests.lock().unwrap();
    let json = String::from_utf8(reqs[0].bytes()).unwrap();
    assert!(!json.contains(FACT), "{json}");
}

/// Strict autonomy asks before every change; a batch would cover the
/// second write under the first's approval without checking it.
#[test]
fn memory_changes_are_never_batched_and_each_is_checked_alone() {
    let b = bench();
    let strict =
        PRESET.replace("id = \"mem\"", "id = \"strict\"") + "[policy]\nautonomy = \"strict\"\n";
    b.m.block_on(b.m.host.put_preset(&b.a, strict)).unwrap();
    let opts = CreateOptions {
        components: Some(harness_core::components::Components {
            batch: true,
            ..Default::default()
        }),
        ..CreateOptions::default()
    };
    let made =
        b.m.host
            .create_session(&b.a, &PresetId::from("strict"), opts);
    let s = b.m.block_on(made).unwrap();
    b.say(&s, SAID);
    let seq = b.seq_of(&s, SAID);
    let good = write_input(FACT, seq, "first Thursday of each month");
    let bad = write_input(FACT, seq, "nothing the person said");
    let calls = [good, bad].map(|v| serde_json::to_string(&v).unwrap());
    b.m.model
        .calls(&[("memory_write", &calls[0]), ("memory_write", &calls[1])]);
    b.say(&s, "Remember it twice.");
    let asked = |b: &Bench| -> Vec<ApprovalRequest> {
        let log = b.m.log(&s).into_iter();
        log.filter_map(|e| match e.event {
            Event::ApprovalRequest(r) => Some(r),
            _ => None,
        })
        .collect()
    };
    let first = asked(&b);
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(first[0].rule, ApprovalRule::Autonomy);
    assert!(first[0].calls.is_empty(), "a memory change asks alone");
    let t = b.m.user_action(&b.shell, &s, &first[0].approval);
    let decided = b.m.host.decide_approval(
        &b.shell,
        &s,
        &first[0].approval,
        DecisionInput::Allow,
        None,
        Some(t),
    );
    b.m.block_on(decided).unwrap();
    // The second is checked on its own and refused before any ask.
    assert_eq!(asked(&b).len(), 1, "the second change never asks");
    let r = b.results(&s);
    let last = r.last().expect("a result");
    assert_eq!(code(last), Some("memory.no_evidence"), "{last:?}");
}

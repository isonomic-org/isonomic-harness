// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The person's memory page (rule MEM-11): revise without evidence, a
//! View kept from the user's shelf, pages and their cursor, a shelf
//! deleted at once, the export and the pause.

mod memory_bench;

use harness_core::*;
use harness_host::*;
use harness_memory::contract::wait;
use harness_memory::{MemoryStore, Origin, Place, Write};
use memory_bench::*;

fn user(b: &Bench, text: &str, at: Millis) -> MemoryRef {
    let w = Write::new(Place::user(), text, at);
    wait(b.m.memory.save(w)).unwrap().memory.reference()
}

fn app(b: &Bench, text: &str, at: Millis) -> MemoryRef {
    let w = Write::new(Place::app("chat", None), text, at);
    wait(b.m.memory.save(w)).unwrap().memory.reference()
}

// T-MEM-11-1
#[test]
fn person_revise_creates_next_revision_without_evidence() {
    let b = bench();
    let first = user(&b, "Prefers metric units.", 0);
    let revise = b.m.host.memories_revise(
        &b.shell,
        &first.id,
        "Prefers metric units and 24-hour time".into(),
    );
    let row = b.m.block_on(revise).unwrap();
    assert_eq!((row.revision, row.evidence_seq), (2, None));
    let kept = wait(b.m.memory.revisions(&first.id));
    let now = kept.last().unwrap();
    assert_eq!(now.reference.revision, 2);
    assert_eq!(now.origin, Origin::Person);
    assert!(now.source.is_none() && !now.tainted);
    // Revision 1's reference still resolves to its old text.
    let old = wait(b.m.memory.get(&first)).expect("revision 1 kept");
    assert_eq!(old.text, "Prefers metric units.");
    // A detector refuses the person too, and the old revision stays.
    let card =
        b.m.host
            .memories_revise(&b.shell, &first.id, "4111 1111 1111 1111".into());
    match b.m.block_on(card) {
        Err(HostError::InvalidInput(m)) => {
            assert_eq!(m, "Not saved: this looks like a payment card number.")
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(wait(b.m.memory.revisions(&first.id)).len(), 2);
}

// T-MEM-11-2
#[test]
fn view_cannot_list_user_scope() {
    let b = bench();
    user(&b, "Lives in Porto.", 0);
    let view = b.m.caller(&b.m.app_token("a2", AppKind::View));
    b.m.scopes.set_memory(&AppId::from("a2"), full());
    let filter = MemoryFilter {
        scope: Some(MemoryScope::User),
        ..MemoryFilter::default()
    };
    let listed = b.m.block_on(b.m.host.memories_list(&view, filter.clone()));
    assert_eq!(listed, Err(HostError::Unauthorized));
    // Nor does any app that names the user's shelf.
    let listed = b.m.block_on(b.m.host.memories_list(&b.a, filter.clone()));
    assert_eq!(listed, Err(HostError::Unauthorized));
    // The shell does.
    let listed =
        b.m.block_on(b.m.host.memories_list(&b.shell, filter))
            .unwrap();
    assert_eq!(listed.items.len(), 1);
}

#[test]
fn pages_go_newest_first_and_their_cursor_carries_on() {
    let b = bench();
    for (n, text) in ["Has a cat.", "Plays chess.", "Reads at night."]
        .iter()
        .enumerate()
    {
        app(&b, text, n as Millis * 1_000);
    }
    let page = |cursor: Option<String>| MemoryFilter {
        cursor,
        limit: 2,
        ..MemoryFilter::default()
    };
    let one =
        b.m.block_on(b.m.host.memories_list(&b.a, page(None)))
            .unwrap();
    let texts: Vec<&str> = one.items.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(texts, ["Reads at night.", "Plays chess."]);
    assert_eq!(one.items[0].app, AppId::from("chat"));
    let two =
        b.m.block_on(b.m.host.memories_list(&b.a, page(one.next)))
            .unwrap();
    let texts: Vec<&str> = two.items.iter().map(|r| r.text.as_str()).collect();
    assert_eq!((texts, two.next), (vec!["Has a cat."], None));
    // Words narrow the rows; a bad cursor or limit is refused.
    let words = MemoryFilter {
        text: Some("CHESS".into()),
        ..MemoryFilter::default()
    };
    let found = b.m.block_on(b.m.host.memories_list(&b.a, words)).unwrap();
    assert_eq!(found.items.len(), 1);
    let bad = page(Some("later".into()));
    let bad = b.m.block_on(b.m.host.memories_list(&b.a, bad));
    assert!(matches!(bad, Err(HostError::InvalidInput(_))), "{bad:?}");
    let big = MemoryFilter {
        limit: 101,
        ..MemoryFilter::default()
    };
    let big = b.m.block_on(b.m.host.memories_list(&b.a, big));
    assert!(matches!(big, Err(HostError::InvalidInput(_))), "{big:?}");
}

#[test]
fn an_app_with_the_grant_changes_no_user_memory_on_the_page() {
    let b = bench();
    let lives = user(&b, "Lives in Porto.", 0);
    let id = &lives.id;
    let revise =
        b.m.host
            .memories_revise(&b.a, id, "Lives in Lisbon.".into());
    assert_eq!(b.m.block_on(revise).map(|_| ()), Err(HostError::NotFound));
    let pin = b.m.host.memories_pin(&b.a, id, true);
    assert_eq!(b.m.block_on(pin), Err(HostError::NotFound));
    let delete = b.m.host.memories_delete(&b.a, id);
    assert_eq!(b.m.block_on(delete), Err(HostError::NotFound));
    assert_eq!(b.m.memory.len(), 1);
    // The app's own memory it changes.
    let cat = app(&b, "Has a cat.", 0);
    let pin = b.m.host.memories_pin(&b.a, &cat.id, true);
    assert_eq!(b.m.block_on(pin), Ok(()));
    b.m.block_on(b.m.host.memories_delete(&b.a, &cat.id))
        .unwrap();
    assert_eq!(b.m.memory.len(), 1);
}

#[test]
fn a_shelf_goes_at_once_and_only_for_its_owner() {
    let b = bench();
    user(&b, "Lives in Porto.", 0);
    app(&b, "Has a cat.", 0);
    app(&b, "Plays chess.", 0);
    let user_all = b.m.host.memories_delete_all(&b.a, MemoryScope::User);
    assert_eq!(b.m.block_on(user_all), Err(HostError::Unauthorized));
    let gone = b.m.host.memories_delete_all(&b.a, MemoryScope::App);
    assert_eq!(b.m.block_on(gone), Ok(2));
    assert!(wait(b.m.memory.list(&Place::app("chat", None))).is_empty());
    let gone = b.m.host.memories_delete_all(&b.shell, MemoryScope::User);
    assert_eq!(b.m.block_on(gone), Ok(1));
}

#[test]
fn the_export_is_one_line_per_memory_lowest_id_first() {
    let b = bench();
    let one = app(&b, "Has a cat.", 0);
    let two = app(&b, "Plays chess.", 5);
    b.m.block_on(b.m.host.memories_delete(&b.a, &one.id))
        .unwrap();
    let three = app(&b, "Reads at night.", 9);
    let text = b.m.block_on(b.m.host.memories_export(&b.a)).unwrap();
    assert!(text.ends_with('\n'));
    let ids: Vec<String> = text
        .lines()
        .map(|l| {
            let v: serde_json::Value = serde_json::from_str(l).unwrap();
            assert_eq!(v["scope"], "app");
            v["id"].as_str().unwrap().to_owned()
        })
        .collect();
    assert_eq!(ids, [two.id.to_string(), three.id.to_string()]);
}

#[test]
fn only_the_shell_pauses_and_a_pause_turns_tools_off() {
    let b = bench();
    let paused = b.m.host.memories_pause(&b.a, true);
    assert_eq!(b.m.block_on(paused), Err(HostError::Unauthorized));
    b.m.block_on(b.m.host.memories_pause(&b.shell, true))
        .unwrap();
    let s = b.create();
    b.say(&s, SAID);
    let seq = b.seq_of(&s, SAID);
    let input = write_input(
        FACT,
        seq,
        "our club meets on the first Thursday of each month",
    );
    b.call(&s, "memory_write", input, "Please remember that.");
    let r = b.results(&s).pop().expect("a result");
    assert_eq!(code(&r), Some("memory.off"), "{r:?}");
    b.m.block_on(b.m.host.memories_pause(&b.shell, false))
        .unwrap();
}

#[test]
fn a_session_created_with_memory_off_has_none() {
    let b = bench();
    user(&b, "Lives in Porto.", 0);
    let opts = CreateOptions {
        memory: Some(false),
        ..CreateOptions::default()
    };
    let made = b.m.host.create_session(&b.a, &PresetId::from("mem"), opts);
    let s = b.m.block_on(made).unwrap();
    b.say(&s, "Hello.");
    assert!(!b.offered().iter().any(|t| t.starts_with("memory_")));
    let log = b.m.log(&s);
    let off = log
        .iter()
        .any(|e| matches!(&e.event, Event::SessionStart(x) if x.memory_off));
    assert!(off, "session.start records memory_off");
    let placed = log.iter().any(|e| match &e.event {
        Event::System(x) => !x.memory.is_empty(),
        _ => false,
    });
    assert!(!placed, "no block");
}

#[test]
fn a_save_in_a_later_turn_places_no_new_block() {
    let b = bench();
    user(&b, "Lives in Porto.", 0);
    user(&b, "Prefers metric units.", 0);
    let s = b.create();
    b.say(&s, "Hello.");
    b.say(&s, SAID);
    let seq = b.seq_of(&s, SAID);
    let input = write_input(
        FACT,
        seq,
        "our club meets on the first Thursday of each month",
    );
    b.call(&s, "memory_write", input, "Please remember that.");
    b.say(&s, "Thanks.");
    let log = b.m.log(&s);
    let blocks: Vec<&System> = log
        .iter()
        .filter_map(|e| match &e.event {
            Event::System(x) if x.origin == SystemOrigin::Context && !x.memory.is_empty() => {
                Some(x)
            }
            _ => None,
        })
        .collect();
    assert_eq!(blocks.len(), 1, "one block");
    assert_eq!(blocks[0].memory.len(), 2);
    assert!(log.iter().any(|e| matches!(e.event, Event::Memory(_))));
}

#[test]
fn a_revision_by_the_person_places_the_block_again_with_a_line() {
    let b = bench();
    let first = user(&b, "Lives in Porto.", 0);
    let s = b.create();
    b.say(&s, "Hello.");
    let revise =
        b.m.host
            .memories_revise(&b.shell, &first.id, "Lives in Lisbon.".into());
    b.m.block_on(revise).unwrap();
    b.say(&s, "I moved, by the way.");
    let records: Vec<System> =
        b.m.log(&s)
            .into_iter()
            .filter_map(|e| match e.event {
                Event::System(x) if x.origin == SystemOrigin::Context && !x.memory.is_empty() => {
                    Some(x)
                }
                _ => None,
            })
            .collect();
    assert_eq!(records.len(), 2);
    assert!(
        records[1].text.ends_with(harness_loop::CHANGED_LINE),
        "{}",
        records[1].text
    );
    assert_eq!(records[1].memory[0].revision, 2);
    let reqs = b.m.model.requests.lock().unwrap();
    let json = String::from_utf8(reqs.last().unwrap().bytes()).unwrap();
    assert!(json.contains("- Lives in Lisbon.\\n"), "{json}");
}

#[test]
fn a_conversation_exports_without_its_memory_and_only_to_its_app() {
    let b = bench();
    user(&b, "Lives in Porto.", 0);
    let s = b.create();
    b.say(&s, "Hello there.");
    let md = b.m.host.export_session(&b.a, &s, ExportFormat::Markdown);
    let md = b.m.block_on(md).unwrap();
    assert_eq!(md.media_type, "text/markdown");
    assert!(md.text.contains("Hello there."));
    assert!(!md.text.contains("Porto"), "no memory text in a transcript");
    assert!(md.children.is_empty());
    let log = b.m.host.export_session(&b.a, &s, ExportFormat::Log);
    let log = b.m.block_on(log).unwrap();
    assert_eq!(log.media_type, "application/jsonl");
    assert_eq!(log.text.lines().count(), b.m.log(&s).len());
    let other = b.m.caller(&b.m.app_token("a2", AppKind::View));
    let denied = b.m.host.export_session(&other, &s, ExportFormat::Log);
    assert_eq!(b.m.block_on(denied).map(|_| ()), Err(HostError::NotFound));
}

#[test]
fn a_log_export_leaves_out_the_text_of_a_forgotten_memory() {
    let b = bench();
    let (s, reference) = saved(&b);
    let export = |b: &Bench| {
        let log = b.m.host.export_session(&b.a, &s, ExportFormat::Log);
        b.m.block_on(log).unwrap().text
    };
    assert!(export(&b).contains("The book club meets"));
    b.m.block_on(b.m.host.memory_forget(&b.shell, &reference.id))
        .unwrap();
    let text = export(&b);
    assert!(!text.contains("The book club meets"), "{text}");
    assert!(text.contains("[memory deleted]"), "{text}");
    // The log itself is as it was written.
    assert_eq!(text.lines().count(), b.m.log(&s).len());
}

#[test]
fn a_log_export_leaves_out_a_write_answered_already_kept_once_forgotten() {
    let b = bench();
    let (s, reference) = saved(&b);
    let input = write_input(
        FACT,
        0,
        "our club meets on the first Thursday of each month",
    );
    b.call(&s, "memory_write", input, "Once more.");
    let r = b.results(&s).pop().expect("a result");
    assert_eq!(all_text(&r), format!("Already kept as {}.", reference.id));
    b.m.block_on(b.m.host.memory_forget(&b.shell, &reference.id))
        .unwrap();
    let log = b.m.host.export_session(&b.a, &s, ExportFormat::Log);
    let text = b.m.block_on(log).unwrap().text;
    assert!(!text.contains("The book club meets"), "{text}");
}

fn approve_write(b: &Bench, session: &SessionId, text: &str) -> ApprovalRequest {
    let input = write_input(text, 0, "first Thursday of each month");
    b.call(session, "memory_write", input, "Remember it.");
    let req =
        b.m.log(session)
            .into_iter()
            .rev()
            .find_map(|e| match e.event {
                Event::ApprovalRequest(r) => Some(r),
                _ => None,
            });
    let req = req.expect("the write asks");
    let t = b.m.user_action(&b.shell, session, &req.approval);
    let decided = b.m.host.decide_approval(
        &b.shell,
        session,
        &req.approval,
        DecisionInput::Allow,
        None,
        Some(t),
    );
    b.m.block_on(decided).unwrap();
    req
}

enum Removal {
    Forget,
    ForgetDuplicate,
    ExpireDuplicate,
}

fn check_approval_export(removal: Removal) {
    let duplicate = !matches!(removal, Removal::Forget);
    let b = bench();
    let s = b.create();
    b.say(&s, SAID);
    if duplicate {
        let input = write_input(FACT, 0, "first Thursday of each month");
        b.call(&s, "memory_write", input, "Remember it.");
    }
    b.call(&s, "fetch_page", Value::object::<&str>([]), "Look it up.");
    let raw = FACT.replace("club meets", "club\nmeets");
    let approval = approve_write(&b, &s, &raw);
    assert!(approval.preview.iter().any(|item| item.value == FACT));
    assert!(approval.summary.contains("The book club"));
    let reference = b.memory_events(&s).pop().expect("saved").reference;
    if duplicate {
        let result = b.results(&s).pop().unwrap();
        assert_eq!(
            all_text(&result),
            format!("Already kept as {}.", reference.id)
        );
    }
    let export = || {
        let log = b.m.host.export_session(&b.a, &s, ExportFormat::Log);
        b.m.block_on(log).unwrap().text
    };
    assert!(export().contains(FACT));
    if matches!(removal, Removal::ExpireDuplicate) {
        for i in 1..=8 {
            let revised = format!("The group meets every {i} weeks.");
            b.m.block_on(b.m.host.memories_revise(&b.shell, &reference.id, revised))
                .unwrap();
            if i == 7 {
                // The original is still the oldest retained revision.
                assert!(export().contains(&serde_json::to_string(&raw).unwrap()));
            }
        }
        let kept = wait(b.m.memory.revisions(&reference.id));
        assert_eq!(kept.len(), 8);
        assert!(kept.iter().all(|m| m.reference != reference));
    } else {
        b.m.block_on(b.m.host.memory_forget(&b.shell, &reference.id))
            .unwrap();
    }
    let text = export();
    assert!(!text.contains("The book club"), "{text}");
    let events: Vec<SessionEvent> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let card = events
        .iter()
        .find_map(|e| match &e.event {
            Event::ApprovalRequest(a) if a.approval == approval.approval => Some(a),
            _ => None,
        })
        .unwrap();
    let deleted = harness_log::recall::MEMORY_DELETED;
    let call = events
        .iter()
        .find_map(|e| match &e.event {
            Event::ToolCall(c) if Some(&c.call) == card.call.as_ref() => Some(c),
            _ => None,
        })
        .unwrap();
    for field in ["text", "quote"] {
        assert_eq!(call.input.get(field).and_then(Value::as_str), Some(deleted));
    }
    assert_eq!(card.summary, deleted);
    assert!(card.preview.iter().all(|item| item.value == deleted));
    let step = events
        .iter()
        .rev()
        .find_map(|e| match &e.event {
            Event::StepStart(_) => e.step.as_ref(),
            _ => None,
        })
        .unwrap();
    let replay = harness_log::request_for(&events, step).unwrap();
    let json = String::from_utf8(replay.bytes()).unwrap();
    assert!(json.contains(deleted));
    assert!(!json.contains("The book club"));
    assert_eq!(b.m.log(&s).len(), events.len());
}

#[test]
fn a_log_export_leaves_a_forgotten_memory_out_of_its_approval_too() {
    check_approval_export(Removal::Forget);
}

#[test]
fn a_duplicate_write_approval_is_redacted_after_forgetting() {
    check_approval_export(Removal::ForgetDuplicate);
}

#[test]
fn a_duplicate_write_is_redacted_when_its_revision_expires() {
    check_approval_export(Removal::ExpireDuplicate);
}

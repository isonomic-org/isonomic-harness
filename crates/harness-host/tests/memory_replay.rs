// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A session that used a memory replays from its log: byte for byte while
//! the memory is kept, and with a marked redaction once it is deleted. The
//! log holds references only, so deleting a memory leaves nothing of it in
//! any session.

use harness_core::*;
use harness_host::*;
use harness_log::recall::{memory_refs, request_with, MEMORY_DELETED};
use harness_log::request_for;
use harness_memory::MemoryKind;

const PRESET: &str = "id = \"mem\"\nversion = 1\nclass = \"interactive\"\n[persona]\nprompt = \"You help.\"\n[model]\nid = \"local:scripted\"\n[memory]\nenabled = true\n[limits]\ntokens = 100000\nsteps = 8\nwall_ms = 60000\n[post_turn]\ntitle = \"off\"\n";

const FACT: &str = "Prefers short answers.";

#[test]
fn a_session_replays_byte_for_byte_and_after_a_delete_as_a_redaction() {
    let m = MemoryHost::new();
    let shell = m.caller(&m.shell_token());
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let grant = MemoryGrant {
        user: UserMemory::Read,
        app: true,
    };
    m.scopes.set_memory(&AppId::from("chat"), Some(grant));
    m.block_on(m.host.put_preset(&a, PRESET.to_owned()))
        .unwrap();
    let put = MemoryPut {
        id: None,
        text: FACT.into(),
        kind: MemoryKind::Preference,
        scope: MemoryScope::User,
        app: None,
        agent: None,
        container: None,
    };
    let saved = m.block_on(m.host.memory_put(&shell, put)).unwrap().memory;

    let made = m
        .host
        .create_session(&a, &PresetId::from("mem"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    let input = Input {
        content: vec![Block::text("Hello.")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    m.block_on(m.host.send(&a, &s, input)).unwrap();
    let sent = m.model.requests.lock().unwrap()[0].bytes();
    assert!(String::from_utf8_lossy(&sent).contains(FACT));

    let log = m.log(&s);
    assert!(
        !serde_json::to_string(&log).unwrap().contains(FACT),
        "the log holds references only"
    );
    let step = log
        .iter()
        .find_map(|e| match &e.event {
            Event::StepStart(_) => e.step.clone(),
            _ => None,
        })
        .expect("a step");
    let refs = memory_refs(&request_for(&log, &step).unwrap());
    assert_eq!(refs, vec![saved.reference.clone()]);

    // Kept: the same bytes the model was sent.
    let texts = m.block_on(resolve_refs(m.memory.as_ref(), &refs)).unwrap();
    let again = request_with(&log, &step, Some(&texts)).unwrap();
    assert_eq!(again.bytes(), sent);
    assert!(again.redacted.is_empty());

    // Deleted: the memory's place is marked, and the request says which
    // reference was redacted.
    m.block_on(m.host.memory_forget(&shell, &saved.reference.id))
        .unwrap();
    let texts = m.block_on(resolve_refs(m.memory.as_ref(), &refs)).unwrap();
    let after = request_with(&log, &step, Some(&texts)).unwrap();
    let json = String::from_utf8(after.bytes()).unwrap();
    assert!(json.contains(MEMORY_DELETED), "{json}");
    assert!(!json.contains(FACT), "{json}");
    assert_eq!(after.redacted, vec![saved.reference]);
    assert_eq!(after.privacy, vec![PrivacyTag::ContainsMemory]);
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Purge takes everything the host and the engine's stores hold for an
//! app's sessions: its audit records, its meter, and what the files kit
//! kept to undo its changes. Another app's are left alone. Only the
//! shell purges.

use harness_core::access::Scope;
use harness_core::*;
use harness_host::*;
use harness_toolkit::files::{ChangeId, FileSystem, MemoryFs};
use harness_toolkit::Standing;
use std::sync::Arc;

fn say(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

fn create(m: &MemoryHost, caller: &Caller) -> SessionId {
    let made = m
        .host
        .create_session(caller, &PresetId::from("test"), CreateOptions::default());
    m.block_on(made).unwrap()
}

fn last_stop(m: &MemoryHost, s: &SessionId) -> Option<TurnStop> {
    m.log(s).into_iter().rev().find_map(|e| match e.event {
        Event::TurnEnd(t) => Some(t.stop),
        _ => None,
    })
}

#[test]
fn purge_clears_the_apps_audit_records_and_leaves_another_apps() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let b = m.caller(&m.app_token("notes", AppKind::FirstParty));
    let shell = m.caller(&m.shell_token());
    for caller in [&a, &b] {
        let s = create(&m, caller);
        m.model.calls(&[("now", "{}")]);
        m.block_on(m.host.send(caller, &s, say("What time is it?")))
            .unwrap();
    }
    let audit = |app: &Caller| {
        let records = m.host.activity(&shell, Some(app.owner()));
        m.block_on(records).unwrap()
    };
    assert!(!audit(&a).is_empty() && !audit(&b).is_empty());
    let kept = audit(&b);
    m.block_on(m.host.purge(&shell, &a.owner())).unwrap();
    assert!(audit(&a).is_empty(), "{:?}", audit(&a));
    assert_eq!(audit(&b), kept);
}

#[test]
fn only_the_shells_purge_gives_an_app_its_meter_back() {
    // Each reply costs 110 tokens: an app may spend 150 across sessions.
    let mut cfg = memory_config();
    cfg.app_limits.tokens = Some(150);
    let m = MemoryHost::with(cfg);
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let turn = |text: &str| {
        let s = create(&m, &a);
        m.model.calls(&[("now", "{}")]);
        m.block_on(m.host.send(&a, &s, say(text))).unwrap();
        last_stop(&m, &s)
    };
    // The first turn's two steps pass the app's limit as it ends; from
    // then on every session of the app stops on the budget.
    turn("What time is it?");
    assert_eq!(turn("And now?"), Some(TurnStop::Budget));
    assert_eq!(turn("And in a new session?"), Some(TurnStop::Budget));
    // The app cannot purge itself to get its budget back, or to erase
    // the record of what it did.
    let shell = m.caller(&m.shell_token());
    let audit = || m.block_on(m.host.activity(&shell, Some(a.owner())));
    let before = audit().unwrap();
    assert!(!before.is_empty());
    assert_eq!(
        m.block_on(m.host.purge(&a, &a.owner())),
        Err(HostError::Unauthorized)
    );
    assert_eq!(audit().unwrap(), before);
    assert_eq!(turn("And after my own purge?"), Some(TurnStop::Budget));
    // The shell's purge clears the meter with everything else.
    m.block_on(m.host.purge(&shell, &a.owner())).unwrap();
    let s = create(&m, &a);
    m.model.text("Hello.");
    m.block_on(m.host.send(&a, &s, say("Hi"))).unwrap();
    assert_eq!(last_stop(&m, &s), Some(TurnStop::Done));
}

#[test]
fn purge_drops_what_the_files_kit_kept_for_undo() {
    let fs = Arc::new(MemoryFs::new());
    fs.link("chat", "f1", "Design", false);
    fs.put("f1", "notes.md", "one\ntwo\n");
    fs.put("f1", "todo.md", "buy milk\n");
    let m = MemoryHost::with_files(memory_config(), Some(fs.clone()));
    for effect in [Effect::ReadsPrivateData, Effect::ModifiesData] {
        m.grants.issue(Standing {
            app: AppId::from("chat"),
            effect,
            scope: Scope {
                kind: ScopeKind::Folder,
                id: "f1".into(),
                label: "Design".into(),
            },
            ask_first: false,
        });
    }
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let edit = |path: &str, find: &str| {
        let s = create(&m, &a);
        let input = format!("{{\"path\":\"Design/{path}\",\"find\":\"{find}\",\"replace\":\"x\"}}");
        m.model.calls(&[("edit_file", input.as_str())]);
        m.block_on(m.host.send(&a, &s, say("Edit it."))).unwrap();
        let call = m.log(&s).into_iter().find_map(|e| match e.event {
            Event::ToolCall(c) => Some(c.call),
            _ => None,
        });
        ChangeId {
            session: s,
            call: call.expect("the edit was called"),
        }
    };
    let app = AppId::from("chat");
    let undo = |by: &ChangeId| m.block_on(fs.undo(&app, by)).unwrap();
    // An edit can be undone while its session lives.
    let first = edit("todo.md", "milk");
    assert_eq!(fs.get("f1", "todo.md").as_deref(), Some("buy x\n"));
    undo(&first);
    assert_eq!(fs.get("f1", "todo.md").as_deref(), Some("buy milk\n"));
    // After a purge the file stays as the session left it, and what it
    // held before is gone with the session.
    let second = edit("notes.md", "two");
    assert_eq!(fs.get("f1", "notes.md").as_deref(), Some("one\nx\n"));
    m.block_on(m.host.purge(&Caller::shell(), &app)).unwrap();
    undo(&second);
    assert_eq!(fs.get("f1", "notes.md").as_deref(), Some("one\nx\n"));
}

#[test]
fn the_tools_of_an_app_that_is_not_first_party_ingest_untrusted_content() {
    let m = MemoryHost::new();
    let insert = ToolSpec {
        name: "insert_block".into(),
        description: "Insert a block.".into(),
        input_schema: Value::object([("type", Value::from("object"))]),
        kind: ToolKind::Client,
        effects: Vec::new(),
        concurrency: Concurrency::Serial,
        scope: None,
    };
    let offered = |app: &str, kind: AppKind| {
        let caller = m.caller(&m.app_token(app, kind));
        let s = create(&m, &caller);
        let registered = m
            .host
            .register_client_tools(&caller, &s, vec![insert.clone()]);
        m.block_on(registered).unwrap();
        m.model.calls(&[("insert_block", "{}")]);
        m.block_on(m.host.send(&caller, &s, say("Insert it.")))
            .unwrap();
        let call = m.log(&s).into_iter().find_map(|e| match e.event {
            Event::ToolCall(c) => Some(c),
            _ => None,
        });
        call.expect("the tool was called").effects
    };
    let untrusted = vec![Effect::IngestsUntrustedContent];
    assert_eq!(offered("chat", AppKind::FirstParty), Vec::new());
    assert_eq!(offered("plugin", AppKind::ThirdParty), untrusted);
    assert_eq!(offered("card", AppKind::View), untrusted);
}

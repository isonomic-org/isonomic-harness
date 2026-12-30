// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Orders of events that the public calls cannot arrange by themselves:
//! a request still queued when its loop panics, and calls that arrive
//! while their app is being purged.

use crate::exec::lock;
use crate::host::Slot;
use crate::*;
use harness_core::*;
use harness_loop::{Input as LoopInput, Output};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;

fn user(text: &str) -> LoopInput {
    LoopInput::User {
        memory: None,
        content: vec![Block::text(text)],
        context: None,
    }
}

fn rig() -> (MemoryHost, Caller, SessionId, Arc<Slot>) {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let made = m
        .host
        .create_session(&a, &PresetId::from("test"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    let slot = m.host.0.slot(&s).unwrap();
    (m, a, s, slot)
}

#[test]
fn a_request_queued_before_a_loop_panic_is_never_sent() {
    let (m, _, s, slot) = rig();
    let inner = m.host.0.clone();
    // The loop asks for a request; no flush has taken it yet.
    let outs = inner.feed(&slot, user("Hi"));
    assert!(outs.iter().any(|o| matches!(o, Output::Request { .. })));
    // The next input panics inside the loop: the session's work is
    // stopped, and only then is what was queued flushed.
    slot.inject_panic.store(true, SeqCst);
    inner.feed(&slot, LoopInput::Tick);
    m.run();
    assert!(
        lock(&m.model.requests).is_empty(),
        "no stream starts after the cancel"
    );
    assert!(lock(&slot.tokens).is_empty());
    // What the loop wrote before the panic was saved, and the turn it
    // opened is sealed as failed.
    let log = m.log(&s);
    let types: Vec<&str> = log.iter().map(|e| e.event.type_name()).collect();
    let count = |name: &str| types.iter().filter(|t| **t == name).count();
    assert_eq!(count("user"), 1);
    assert_eq!(count("step.start"), count("step.end"));
    let end = log.iter().rev().find_map(|e| match &e.event {
        Event::TurnEnd(t) => Some(t.clone()),
        _ => None,
    });
    let end = end.unwrap();
    assert_eq!(end.stop, TurnStop::Failed);
    assert_eq!(end.error.unwrap().code, "loop.panic");
    assert_eq!(types.last(), Some(&"session.status"));
}

#[test]
fn a_failed_session_starts_no_tool() {
    let (m, a, s, slot) = rig();
    let inner = m.host.0.clone();
    m.model.calls(&[("now", "{}")]);
    let input = Input {
        content: vec![Block::text("What time is it?")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    m.block_on(m.host.send(&a, &s, input)).unwrap();
    // A call the loop asked for before the session failed is not run.
    let call = m.log(&s).into_iter().find_map(|e| match e.event {
        Event::ToolCall(c) => Some(c),
        _ => None,
    });
    let spec = slot.cfg.tools.iter().find(|t| t.name == "now").cloned();
    slot.failed.store(true, SeqCst);
    let run = Output::RunTool {
        call: call.unwrap(),
        spec: spec.unwrap(),
    };
    let tasks = lock(&inner.state).handles.len();
    inner.side_effect(&slot, run);
    assert_eq!(
        lock(&inner.state).handles.len(),
        tasks,
        "no task was started"
    );
}

#[test]
fn an_app_being_purged_gets_no_session_and_loads_none() {
    let (m, a, s, _) = rig();
    let app = a.owner();
    // A second host over the same store has the session only in the store.
    let create = |m: &MemoryHost| {
        let made = m
            .host
            .create_session(&a, &PresetId::from("test"), CreateOptions::default());
        m.block_on(made)
    };
    lock(&m.host.0.state).purging.insert(app.clone());
    assert_eq!(create(&m), Err(HostError::NotFound));
    // A session that is not loaded yet is not loaded now.
    let held = lock(&m.host.0.state).sessions.remove(&s);
    assert!(held.is_some());
    let opened = m.block_on(m.host.open_session(&a, &s)).map(|_| ());
    assert_eq!(opened, Err(HostError::NotFound));
    // Another purge of the app meanwhile waits and removes nothing; the
    // first one still owns the app.
    let mut again = m.host.purge(&Caller::shell(), &app);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    assert!(again.as_mut().poll(&mut cx).is_pending());
    drop(again);
    assert!(!m.log(&s).is_empty());
    assert!(lock(&m.host.0.state).purging.contains(&app));
    // Once the purge is over the app is let in again.
    lock(&m.host.0.state).purging.remove(&app);
    assert!(m.block_on(m.host.open_session(&a, &s)).is_ok());
    assert!(create(&m).is_ok());
    let report = m.block_on(m.host.purge(&Caller::shell(), &app)).unwrap();
    assert_eq!(report.sessions, 2);
    assert!(!lock(&m.host.0.state).purging.contains(&app));
    assert!(create(&m).is_ok());
}

#[test]
fn a_purged_session_saves_and_publishes_nothing_more() {
    let (m, a, s, slot) = rig();
    let inner = m.host.0.clone();
    let mut sub = m.block_on(m.host.subscribe(&a, &s, 0)).unwrap();
    let before = m.log(&s).len();
    for _ in 0..before {
        m.block_on(sub.next()).unwrap();
    }
    // Work that was on its way when the purge marked the session.
    slot.purged.store(true, SeqCst);
    inner.feed(&slot, LoopInput::Rename("Late".into()));
    m.block_on(inner.flush(&slot));
    assert_eq!(m.log(&s).len(), before, "nothing was appended");
    assert!(lock(&slot.outbox).is_empty());
    let audit = m.block_on(m.host.activity(&Caller::shell(), None)).unwrap();
    assert!(audit.iter().all(|r| r.kind != "title"));
    // The purge itself then removes the session whole.
    slot.purged.store(false, SeqCst);
    let report = m
        .block_on(m.host.purge(&Caller::shell(), &a.owner()))
        .unwrap();
    assert_eq!(report.sessions, 1);
    assert!(m.log(&s).is_empty());
    assert!(slot.purged.load(SeqCst));
    assert_eq!(m.block_on(sub.next()), None);
}

#[test]
fn a_purged_session_is_not_archived() {
    let (m, a, s, slot) = rig();
    let row = || {
        let rows = m.block_on(harness_log::all_meta(&*m.store, None)).unwrap();
        rows.into_iter().find(|r| r.id == s)
    };
    // The purge has marked the session and not yet dropped it: the call
    // still finds it held.
    slot.purged.store(true, SeqCst);
    let archived = m.block_on(m.host.archive_session(&a, &s, true));
    assert_eq!(archived, Err(HostError::NotFound));
    assert!(!row().unwrap().archived, "the row was not written");
    assert!(!lock(&slot.meta).archived);
    // A session that is not purged is archived.
    slot.purged.store(false, SeqCst);
    m.block_on(m.host.archive_session(&a, &s, true)).unwrap();
    assert!(row().unwrap().archived);
}

const SKILLED: &str = "id = \"helper\"\nversion = 1\nclass = \"interactive\"\n[persona]\nprompt = \"You help.\"\n[model]\nid = \"test:scripted\"\n[tools]\nallow = [\"now\", \"skill_view\", \"skill_search\"]\n[skills]\nuse = [\"bundled\"]\n[limits]\ntokens = 100000\nsteps = 8\nwall_ms = 60000\n";

#[test]
fn a_session_a_purge_refuses_leaves_no_skills_state() {
    let skills = Arc::new(harness_skills::MemorySkills::new());
    let text = "---\nname: notes\ndescription: How to take notes.\n---\nWrite them down.\n";
    skills.put(harness_skills::Root::Bundled, None, "notes", text);
    let m = MemoryHost::with_services(memory_config(), None, Some(skills));
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    m.block_on(m.host.put_preset(&a, SKILLED.to_owned()))
        .unwrap();
    let made = m
        .host
        .create_session(&a, &PresetId::from("helper"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    let inner = m.host.0.clone();
    let kit = inner.skills().cloned().unwrap();
    assert!(kit.offered(&s).is_some());
    m.model.text("Hello.");
    let input = Input {
        content: vec![Block::text("Hi")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    m.block_on(m.host.send(&a, &s, input)).unwrap();
    let turn = m.log(&s).into_iter().find_map(|e| e.turn).unwrap();
    let fork = || {
        let at = ForkPoint::AfterTurn(turn.clone());
        m.block_on(m.host.fork_session(&a, &s, at, ForkReason::Branch))
    };
    // The id the next fork gets, to look for what is kept under it.
    let next = || {
        let n = inner.ids.load(SeqCst) + 1;
        SessionId::new(format!("ses_{}_{n:04}", inner.now()))
    };
    let child = next();
    assert_eq!(fork(), Ok(child.clone()));
    assert!(kit.offered(&child).is_some());

    // A fork made while the app is purged is not kept, and neither is
    // what it was offered.
    let (app, refused) = (a.owner(), next());
    lock(&inner.state).purging.insert(app.clone());
    assert_eq!(fork(), Err(HostError::NotFound));
    assert!(kit.offered(&refused).is_none());
    lock(&inner.state).purging.remove(&app);

    // A load sets the session's skills up again, as after a restart.
    let unload = || {
        lock(&inner.state).sessions.remove(&s).unwrap();
        kit.forget(std::slice::from_ref(&s));
    };
    unload();
    assert!(m.block_on(m.host.open_session(&a, &s)).is_ok());
    assert!(kit.offered(&s).is_some());
    // A load the purge refuses leaves none of it.
    unload();
    lock(&inner.state).purging.insert(app.clone());
    let opened = m.block_on(m.host.open_session(&a, &s)).map(|_| ());
    assert_eq!(opened, Err(HostError::NotFound));
    assert!(kit.offered(&s).is_none());
    assert!(inner.slot(&s).is_none());
}

/// Commands on the person's machine are for interactive sessions only: a
/// scheduled or delegated session is offered no shell tool, whatever its
/// preset and the app's grants say.
#[test]
fn only_an_interactive_session_is_offered_the_shell_kit() {
    use harness_toolkit::shell::{ExecBackend, ScriptedExec};
    let exec = Arc::new(ScriptedExec::host()) as Arc<dyn ExecBackend>;
    let m = MemoryHost::with_backends(memory_config(), None, None, Some(exec));
    for effect in [Effect::ReadsPrivateData, Effect::ExecutesCode] {
        m.grants.issue(harness_toolkit::Standing {
            app: AppId::from("chat"),
            effect,
            scope: harness_core::access::Scope {
                kind: ScopeKind::Folder,
                id: "f1".into(),
                label: "Design".into(),
            },
            ask_first: true,
        });
    }
    let inner = m.host.0.clone();
    let offered = |class: &str| {
        let text = format!(
            "id = \"p\"\nversion = 1\nclass = \"{class}\"\n[persona]\nname = \"Helper\"\n[model]\nid = \"test:scripted\"\n[tools]\nallow = [\"now\"]\n[kits]\nuse = [\"shell\"]\n[limits]\ntokens = 100000\nsteps = 8\nwall_ms = 60000\n"
        );
        let parsed = harness_preset::parse(&text);
        let preset = parsed.preset.expect("the preset is valid");
        let (app, session) = (AppId::from("chat"), SessionId::from("s1"));
        inner
            .kit_tools(&preset, &app, &session, Some(&Profile::Standard), None)
            .offered
    };
    assert_eq!(
        offered("interactive"),
        [
            "run_command",
            "process_read",
            "process_stop",
            "process_write"
        ]
    );
    assert!(offered("autonomous").is_empty());
    assert!(offered("delegated").is_empty());
}

#[test]
fn covered_picks_the_first_scope_a_grant_allows_then_one_that_asks() {
    use harness_core::access::{Access, GrantAnswer, Scope};
    let (m, _, _, slot) = rig();
    let folder = |id: &str| Scope {
        kind: ScopeKind::Folder,
        id: id.into(),
        label: id.into(),
    };
    for (id, ask_first) in [("f2", true), ("f3", false), ("f4", true)] {
        m.grants.issue(harness_toolkit::Standing {
            app: AppId::from("chat"),
            effect: Effect::ReadsPrivateData,
            scope: folder(id),
            ask_first,
        });
    }
    let spec = ToolSpec {
        name: "list_dir".into(),
        description: "Lists.".into(),
        input_schema: Value::object([("type", Value::from("object"))]),
        kind: ToolKind::Engine,
        effects: vec![Effect::ReadsPrivateData],
        concurrency: Concurrency::Serial,
        scope: Some(ScopeKind::Folder),
    };
    let judged = |first: &str, also: &[&str]| {
        let mut access = Access {
            sensitive: false,
            scope: folder(first),
            preview: Vec::new(),
            reversible: true,
            remember: Remember::Session,
            confined: false,
            effects: None,
            also: also.iter().map(|id| folder(id)).collect(),
            adds: Vec::new(),
        };
        let answer = m.host.0.covered(&slot, &spec, &mut access);
        (answer, access.scope.id)
    };
    let allow = |id: &str| (GrantAnswer::Allow, id.to_owned());
    let ask = |id: &str| (GrantAnswer::Ask, id.to_owned());
    assert_eq!(judged("f3", &["f1"]), allow("f3"));
    // An allow anywhere beats an earlier ask.
    assert_eq!(judged("f1", &["f2", "f3", "f4"]), allow("f3"));
    assert_eq!(judged("f2", &["f3"]), allow("f3"));
    // With no allow, the access's own scope asks first, then the others.
    assert_eq!(judged("f2", &["f4", "f5"]), ask("f2"));
    assert_eq!(judged("f1", &["f5", "f4", "f2"]), ask("f4"));
    // Nothing covers it: the access's own scope, denied.
    let (answer, id) = judged("f1", &["f5"]);
    assert!(matches!(answer, GrantAnswer::Deny(_)), "{answer:?}");
    assert_eq!(id, "f1");
}

#[test]
fn a_hang_with_no_request_open_fails_the_session_at_the_first_fire() {
    let (m, a, s, slot) = rig();
    let inner = m.host.0.clone();
    m.model.text("Hello.");
    let hi = Input {
        content: vec![Block::text("Hi")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    m.block_on(m.host.send(&a, &s, hi)).unwrap();
    m.run();
    assert!(
        lock(&slot.tokens).is_empty(),
        "a finished request leaves no token"
    );
    // A turn whose request is never started: nothing is open.
    inner.feed(&slot, user("Again"));
    lock(&slot.outbox).retain(|o| !matches!(o, Output::Request { .. }));
    m.advance(11_000);
    assert!(slot.failed.load(SeqCst));
}

#[test]
fn a_preset_being_stored_takes_no_second_version_meanwhile() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let key = (Some(AppId::from("chat")), PresetId::from("helper"));
    // As if another call were writing a version of it right now.
    lock(&m.host.0.state).presets_writing.insert(key.clone());
    let Err(HostError::InvalidPreset(d)) = m.block_on(m.host.put_preset(&a, SKILLED.to_owned()))
    else {
        panic!("one version is written at a time")
    };
    assert!(
        d.iter().any(|d| d.message.contains("being stored")),
        "{d:?}"
    );
    let listed = m.block_on(m.host.list_presets(&a)).unwrap();
    assert!(listed.iter().all(|p| p.reference.id.as_str() != "helper"));
    // Once that write is done, the number is free.
    lock(&m.host.0.state).presets_writing.remove(&key);
    let made = m
        .block_on(m.host.put_preset(&a, SKILLED.to_owned()))
        .unwrap();
    assert_eq!(made.version, 1);
}

#[test]
fn an_app_is_not_removed_while_one_of_its_presets_is_being_stored() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let (shell, chat) = (m.caller(&m.shell_token()), AppId::from("chat"));
    m.block_on(m.host.put_preset(&a, SKILLED.to_owned()))
        .unwrap();
    let helper = PresetId::from("helper");
    let made = m.host.create_session(&a, &helper, CreateOptions::default());
    let s = m.block_on(made).unwrap();
    // As if a call were writing a version of it right now.
    let key = (Some(chat.clone()), helper);
    lock(&m.host.0.state).presets_writing.insert(key.clone());
    let busy = m.block_on(m.host.remove_app(&shell, &chat));
    assert!(matches!(busy, Err(HostError::InvalidInput(_))), "{busy:?}");
    // Nothing went: not the session, not the preset.
    assert!(m.block_on(m.host.open_session(&a, &s)).is_ok());
    assert_eq!(m.block_on(m.presets.list()).unwrap().len(), 1);
    // While an app is removed it stores no preset.
    lock(&m.host.0.state).presets_writing.remove(&key);
    lock(&m.host.0.state).presets_removing.insert(chat.clone());
    let Err(HostError::InvalidPreset(d)) = m.block_on(m.host.put_preset(&a, SKILLED.to_owned()))
    else {
        panic!("no preset is stored for an app that is being removed")
    };
    assert!(
        d.iter().any(|d| d.message.contains("being removed")),
        "{d:?}"
    );
    let twice = m.block_on(m.host.remove_app(&shell, &chat));
    assert!(
        matches!(twice, Err(HostError::InvalidInput(_))),
        "{twice:?}"
    );
    lock(&m.host.0.state).presets_removing.remove(&chat);
    assert_eq!(
        m.block_on(m.host.remove_app(&shell, &chat))
            .map(|r| r.sessions),
        Ok(1)
    );
    assert!(m.block_on(m.presets.list()).unwrap().is_empty());
    assert!(!lock(&m.host.0.state).presets_removing.contains(&chat));
}

#[test]
fn a_session_is_not_made_on_a_preset_read_before_its_app_was_removed() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let (shell, chat) = (m.caller(&m.shell_token()), AppId::from("chat"));
    m.block_on(m.host.put_preset(&a, SKILLED.to_owned()))
        .unwrap();
    let helper = PresetId::from("helper");
    // A create that has read its preset and waits; meanwhile the app is
    // removed, its presets with it.
    let at = m.host.0.removals();
    let read = m.block_on(m.host.get_preset(&a, &helper)).unwrap();
    m.block_on(m.host.remove_app(&shell, &chat)).unwrap();
    let opts = CreateOptions::default();
    let late = m.host.create_with(&a, &helper, Some((read, at)), opts);
    assert_eq!(m.block_on(late), Err(HostError::NotFound));
    let rows = m.block_on(harness_log::all_meta(&*m.store, None)).unwrap();
    assert!(rows.is_empty(), "{rows:?}");
    // A create that begins afterwards finds no such preset.
    let opts = CreateOptions::default();
    let after = m.block_on(m.host.create_session(&a, &helper, opts));
    assert_eq!(after, Err(HostError::NotFound));
}

#[test]
fn a_session_is_made_on_a_preset_read_before_its_app_was_purged() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let (shell, chat) = (m.caller(&m.shell_token()), AppId::from("chat"));
    m.block_on(m.host.put_preset(&a, SKILLED.to_owned()))
        .unwrap();
    let helper = PresetId::from("helper");
    // A purge keeps the app's presets: a create that read its preset
    // before the purge ended goes on.
    let at = m.host.0.removals();
    let read = m.block_on(m.host.get_preset(&a, &helper)).unwrap();
    m.block_on(m.host.purge(&shell, &chat)).unwrap();
    let opts = CreateOptions::default();
    let late = m.host.create_with(&a, &helper, Some((read, at)), opts);
    let s = m.block_on(late).unwrap();
    assert!(m.block_on(m.host.open_session(&a, &s)).is_ok());
}

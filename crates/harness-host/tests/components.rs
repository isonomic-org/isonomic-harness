// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The components an app offers at creation (`docs/components.md`):
//! checked, recorded in `session.start`, narrowing the preset's display
//! and ask tools, the catalog in the system text, from a first-party app
//! only, and all of it kept across a restart and a fork.

use harness_core::ask::{ask_tool_spec, ASK_SPECS};
use harness_core::components::{self, Components};
use harness_core::*;
use harness_host::*;
use harness_log::SessionStore;

const CATALOG: &str = "Use show_table for 3 or more items. Use ask_period for a range of dates.";

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn set(show: &[&str], ask: &[&str], catalog: Option<&str>) -> Components {
    Components {
        show: names(show),
        ask: names(ask),
        catalog: catalog.map(str::to_owned),
        batch: false,
    }
}

fn app(m: &MemoryHost, kind: AppKind) -> Caller {
    m.caller(&m.app_token("chat", kind))
}

fn create(m: &MemoryHost, c: &Caller, offer: Option<Components>) -> Result<SessionId, HostError> {
    let opts = CreateOptions {
        components: offer,
        ..CreateOptions::default()
    };
    let s = m.block_on(m.host.create_session(c, &PresetId::from("chat"), opts))?;
    let specs = ASK_SPECS.iter().map(ask_tool_spec).collect();
    m.block_on(m.host.register_client_tools(c, &s, specs))
        .unwrap();
    Ok(s)
}

fn turn(m: &MemoryHost, c: &Caller, s: &SessionId, said: &str) {
    m.model.text("Sure.");
    m.model.text("A title");
    let input = Input {
        content: vec![Block::text(said)],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    m.block_on(m.host.send(c, s, input)).unwrap();
    m.host.tick();
}

fn start(m: &MemoryHost, s: &SessionId) -> SessionStart {
    let log = m.log(s);
    let found = log.iter().find_map(|e| match &e.event {
        Event::SessionStart(st) if &e.session == s => Some(st.clone()),
        _ => None,
    });
    found.unwrap()
}

/// The display and ask tools of the latest step that listed tools.
fn offered(m: &MemoryHost, s: &SessionId) -> (Vec<String>, Vec<String>) {
    let log = m.log(s);
    let tools = log.iter().rev().find_map(|e| match &e.event {
        Event::StepStart(st) if &e.session == s => st.tools.clone(),
        _ => None,
    });
    let tools = tools.unwrap_or_default();
    let of = |want: fn(&ToolSpec) -> bool| {
        tools
            .iter()
            .filter(|t| want(t))
            .map(|t| t.name.clone())
            .collect()
    };
    (
        of(|t| t.kind == ToolKind::Display),
        of(|t| t.kind == ToolKind::Client && ask::ask_spec(&t.name).is_some()),
    )
}

/// The latest `system(preset)` text.
fn system(m: &MemoryHost, s: &SessionId) -> String {
    let log = m.log(s);
    let text = log.iter().rev().find_map(|e| match &e.event {
        Event::System(x) if &e.session == s && x.origin == SystemOrigin::Preset => {
            Some(x.text.clone())
        }
        _ => None,
    });
    text.unwrap()
}

#[test]
fn without_a_set_the_session_offers_the_presets_and_records_none() {
    let m = MemoryHost::new();
    let a = app(&m, AppKind::FirstParty);
    let s = create(&m, &a, None).unwrap();
    assert_eq!(start(&m, &s).components, None);
    turn(&m, &a, &s, "Hi");
    let (shows, asks) = offered(&m, &s);
    assert_eq!(
        shows,
        ["show_table", "show_steps", "show_metrics", "show_chart"]
    );
    assert_eq!(
        asks,
        ["ask_form", "ask_decisions", "ask_time_slot", "ask_period"]
    );
}

#[test]
fn a_set_narrows_the_offer_and_its_catalog_joins_the_system_text() {
    let m = MemoryHost::new();
    let a = app(&m, AppKind::FirstParty);
    // The app's order does not matter; a name the preset does not list
    // (ask_amount) is not offered.
    let offer = set(
        &["show_chart", "show_table"],
        &["ask_period", "ask_amount"],
        Some(&format!("\n{CATALOG}\n")),
    );
    let s = create(&m, &a, Some(offer)).unwrap();
    let recorded = start(&m, &s).components.expect("recorded");
    assert_eq!(recorded.catalog.as_deref(), Some(CATALOG), "trimmed");
    turn(&m, &a, &s, "Hi");
    let (shows, asks) = offered(&m, &s);
    assert_eq!(shows, ["show_table", "show_chart"]);
    assert_eq!(asks, ["ask_period"]);
    assert!(system(&m, &s).ends_with(&format!("\n\n{CATALOG}")));
    let request = m.model.requests.lock().unwrap()[0].system.clone();
    assert!(request.contains(CATALOG), "the model reads it");
}

#[test]
fn a_set_with_no_component_offers_none_and_leaves_the_catalog_out() {
    let m = MemoryHost::new();
    let a = app(&m, AppKind::FirstParty);
    let s = create(&m, &a, Some(set(&[], &[], Some(CATALOG)))).unwrap();
    turn(&m, &a, &s, "Hi");
    assert_eq!(offered(&m, &s), (vec![], vec![]));
    assert!(!system(&m, &s).contains(CATALOG));
}

#[test]
fn a_set_that_cannot_be_taken_creates_no_session() {
    let m = MemoryHost::new();
    let a = app(&m, AppKind::FirstParty);
    let cases = [
        (
            set(&["show_map"], &[], None),
            "show[0]: \"show_map\" is not a show component.",
        ),
        (
            set(&[], &["ask_user"], None),
            "ask[0]: \"ask_user\" is not an ask component.",
        ),
        (
            set(&["show_table", "show_table"], &[], None),
            "show[1]: \"show_table\" is listed twice.",
        ),
        (set(&[], &[], Some(" ")), "The catalog is blank."),
    ];
    for (offer, why) in cases {
        let err = create(&m, &a, Some(offer)).unwrap_err();
        assert_eq!(err, HostError::InvalidInput(why.into()));
    }
    let long = "a".repeat(components::CATALOG_MAX + 1);
    let err = create(&m, &a, Some(set(&[], &[], Some(&long)))).unwrap_err();
    assert!(matches!(err, HostError::InvalidInput(_)), "{err:?}");
    assert!(m.store.sessions().is_empty());
}

#[test]
fn only_a_first_party_app_sends_a_catalog() {
    let m = MemoryHost::new();
    let other = app(&m, AppKind::ThirdParty);
    let err = create(&m, &other, Some(set(&["show_table"], &[], Some(CATALOG)))).unwrap_err();
    let only = "Only a first-party app may send a component catalog.";
    assert_eq!(err, HostError::InvalidInput(only.into()));
    // Without a catalog, its set is taken.
    let s = create(&m, &other, Some(set(&["show_table"], &[], None))).unwrap();
    turn(&m, &other, &s, "Hi");
    assert_eq!(offered(&m, &s).0, ["show_table"]);
}

/// A second host over a copy of the first one's store.
fn restart(m: &MemoryHost) -> (MemoryHost, Caller) {
    let m2 = MemoryHost::with(memory_config());
    for id in m.store.sessions() {
        let events = m.store.events(&id);
        m2.block_on(SessionStore::append(&*m2.store, &id, &events))
            .unwrap();
    }
    for meta in m.block_on(harness_log::all_meta(&*m.store, None)).unwrap() {
        m2.block_on(SessionStore::put_meta(&*m2.store, &meta))
            .unwrap();
    }
    let a2 = app(&m2, AppKind::FirstParty);
    (m2, a2)
}

#[test]
fn the_set_and_its_catalog_survive_a_restart_and_a_fork() {
    let m = MemoryHost::new();
    let a = app(&m, AppKind::FirstParty);
    let s = create(
        &m,
        &a,
        Some(set(&["show_metrics"], &["ask_form"], Some(CATALOG))),
    )
    .unwrap();
    turn(&m, &a, &s, "Hi");
    let before = system(&m, &s);

    let (m2, a2) = restart(&m);
    let specs = ASK_SPECS.iter().map(ask_tool_spec).collect();
    m2.block_on(m2.host.register_client_tools(&a2, &s, specs))
        .unwrap();
    turn(&m2, &a2, &s, "Still there?");
    assert_eq!(
        offered(&m2, &s),
        (names(&["show_metrics"]), names(&["ask_form"]))
    );
    assert_eq!(
        system(&m2, &s),
        before,
        "no new system text after the restart"
    );

    let log = m2.log(&s);
    let first = log
        .iter()
        .find_map(|e| match (&e.event, &e.turn) {
            (Event::TurnEnd(_), Some(t)) if e.session == s => Some(t.clone()),
            _ => None,
        })
        .unwrap();
    let fork = m2
        .block_on(
            m2.host
                .fork_session(&a2, &s, ForkPoint::AfterTurn(first), ForkReason::Edit),
        )
        .unwrap();
    assert_eq!(start(&m2, &fork).components, start(&m2, &s).components);
    turn(&m2, &a2, &fork, "From here.");
    assert_eq!(offered(&m2, &fork).0, ["show_metrics"]);
}

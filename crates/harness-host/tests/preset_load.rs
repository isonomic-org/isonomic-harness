// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A session loads, and runs a turn, after the preset it was created
//! under has left the host: the host that made it is gone, and the app
//! has moved its preset on to another version since.

use harness_core::*;
use harness_host::*;

fn text(version: u32, prompt: &str) -> String {
    format!(
        "id = \"mine\"\nversion = {version}\n[persona]\nprompt = \"{prompt}\"\n\
         [model]\nid = \"test:mine\"\n\
         [limits]\ntokens = 1000\nsteps = 4\nwall_ms = 1000\n"
    )
}

fn caller(m: &MemoryHost) -> Caller {
    m.caller(&m.app_token("notes", AppKind::FirstParty))
}

#[test]
fn f6_session_loads_without_its_preset() {
    let first = MemoryHost::new();
    let app = caller(&first);
    let v1 = first.block_on(first.host.put_preset(&app, text(1, "You keep notes.")));
    let v1 = v1.unwrap();
    let made = first
        .host
        .create_session(&app, &v1.id, CreateOptions::default());
    let s = first.block_on(made).unwrap();
    let v2 = first.block_on(first.host.put_preset(&app, text(2, "You draw maps.")));
    assert_eq!(v2.unwrap().version, 2);

    // A host started again over the same stores: nothing of the preset
    // is in memory, and the app's latest version is another one.
    let second = MemoryHost::builder()
        .restarted(first.store.clone(), first.presets.clone())
        .build();
    let app = caller(&second);
    assert_eq!(second.block_on(second.host.recover()), Ok(1));
    let opened = second.block_on(second.host.open_session(&app, &s)).unwrap();
    assert_eq!(opened.summary.preset, v1);
    let before = second.model.requests.lock().unwrap().len();
    second.model.text("Noted.");
    let input = Input {
        content: vec![Block::text("Still there?")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    second.block_on(second.host.send(&app, &s, input)).unwrap();
    let requests = second.model.requests.lock().unwrap();
    let request = requests.get(before).expect("the turn asked the model");
    assert!(
        request.system.contains("You keep notes."),
        "{}",
        request.system
    );
    assert!(!request.system.contains("You draw maps."));
    assert_eq!(request.model, "test:mine");
    drop(requests);
    let log = second.log(&s);
    let end = log.iter().rev().find_map(|e| match &e.event {
        Event::TurnEnd(t) => Some(t.stop.clone()),
        _ => None,
    });
    assert_eq!(end, Some(TurnStop::Done));
}

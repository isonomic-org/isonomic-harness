// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `create_session_at`: a session on the preset version its caller
//! checked, refused when the preset has moved on.

use harness_core::*;
use harness_host::*;

fn preset(version: u32, title_model: &str) -> String {
    format!(
        "id = \"notes\"\nversion = {version}\nname = \"Notes\"\nclass = \"interactive\"\n\n\
         [persona]\nprompt = \"You take notes.\"\n\n\
         [model]\nid = \"test:scripted\"\nmax_output_tokens = 256\nreasoning = \"off\"\n\
         title_model = \"{title_model}\"\n\n\
         [limits]\ntokens = 20000\nsteps = 8\nwall_ms = 60000\n"
    )
}

fn started(m: &MemoryHost, s: &SessionId) -> PresetRef {
    m.log(s)
        .into_iter()
        .find_map(|e| match e.event {
            Event::SessionStart(st) => Some(st.preset),
            _ => None,
        })
        .expect("session.start")
}

#[test]
fn a_session_runs_on_the_checked_version_and_is_refused_once_it_moved() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let v1 = m
        .block_on(m.host.put_preset(&a, preset(1, "test:small")))
        .unwrap();
    let s = m
        .block_on(m.host.create_session_at(&a, &v1, CreateOptions::default()))
        .unwrap();
    assert_eq!(started(&m, &s), v1);

    // A new version is stored after the caller checked the first one.
    let v2 = m
        .block_on(m.host.put_preset(&a, preset(2, "test:other")))
        .unwrap();
    assert_eq!(v2.version, 2);
    let moved = m.block_on(m.host.create_session_at(&a, &v1, CreateOptions::default()));
    match moved {
        Err(HostError::InvalidInput(why)) => {
            assert_eq!(why, "The preset notes is at version 2, not 1.")
        }
        other => panic!("{other:?}"),
    }
    // Checked again, the new version opens.
    let s2 = m
        .block_on(m.host.create_session_at(&a, &v2, CreateOptions::default()))
        .unwrap();
    assert_eq!(started(&m, &s2), v2);

    // No such preset, or no such version.
    let none = PresetRef {
        id: PresetId::from("missing"),
        version: 1,
    };
    let r = m.block_on(
        m.host
            .create_session_at(&a, &none, CreateOptions::default()),
    );
    assert_eq!(r, Err(HostError::NotFound));
    let later = PresetRef {
        version: 9,
        ..v2.clone()
    };
    let r = m.block_on(
        m.host
            .create_session_at(&a, &later, CreateOptions::default()),
    );
    assert!(matches!(r, Err(HostError::InvalidInput(_))), "{r:?}");
}

#[test]
fn a_built_in_preset_opens_at_its_version() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let plain = m
        .block_on(
            m.host
                .create_session(&a, &PresetId::from("test"), CreateOptions::default()),
        )
        .unwrap();
    let at = started(&m, &plain);
    let s = m
        .block_on(m.host.create_session_at(&a, &at, CreateOptions::default()))
        .unwrap();
    assert_eq!(started(&m, &s), at);
}

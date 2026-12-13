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

fn get(m: &MemoryHost, a: &Caller, id: &str) -> StoredPreset {
    m.block_on(m.host.get_preset(a, &PresetId::from(id)))
        .unwrap()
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
    let checked = get(&m, &a, "notes");
    let s = m
        .block_on(
            m.host
                .create_session_at(&a, &checked, CreateOptions::default()),
        )
        .unwrap();
    assert_eq!(started(&m, &s), v1);

    // A new version is stored after the caller checked the first one.
    let v2 = m
        .block_on(m.host.put_preset(&a, preset(2, "test:other")))
        .unwrap();
    let moved = m.block_on(
        m.host
            .create_session_at(&a, &checked, CreateOptions::default()),
    );
    match moved {
        Err(HostError::InvalidInput(why)) => {
            assert_eq!(
                why,
                "The preset notes is now chat's version 2, not the one checked."
            )
        }
        other => panic!("{other:?}"),
    }
    // Checked again, the new version opens.
    let again = get(&m, &a, "notes");
    let s2 = m
        .block_on(
            m.host
                .create_session_at(&a, &again, CreateOptions::default()),
        )
        .unwrap();
    assert_eq!(started(&m, &s2), v2);
}

#[test]
fn an_app_preset_under_a_built_in_id_is_not_the_checked_built_in() {
    let own = |version| preset(version, "test:other").replace("\"notes\"", "\"test\"");
    // An app's own `test` is refused and not stored, so the built-in
    // that was checked is still the one the app gets.
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let built_in = get(&m, &a, "test");
    assert_eq!(built_in.owner, None);
    let refused = m.block_on(m.host.put_preset(&a, own(built_in.reference.version)));
    assert!(matches!(refused, Err(HostError::InvalidPreset(_))));
    let at = CreateOptions::default();
    let s = m.block_on(m.host.create_session_at(&a, &built_in, at));
    assert_eq!(started(&m, &s.unwrap()), built_in.reference);

    // One kept under that id from before is what the app gets now, at the
    // same version number: not the built-in that was checked.
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let kept = PresetRecord {
        owner: AppId::from("chat"),
        id: PresetId::from("test"),
        version: built_in.reference.version,
        text: own(built_in.reference.version),
    };
    m.block_on(m.presets.put(&kept)).unwrap();
    let built_in = get(&m, &m.caller(&m.shell_token()), "test");
    assert_eq!(built_in.owner, None);
    let r = m.block_on(
        m.host
            .create_session_at(&a, &built_in, CreateOptions::default()),
    );
    match r {
        Err(HostError::InvalidInput(why)) => assert!(why.contains("chat's version"), "{why}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_built_in_preset_opens_as_checked() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let checked = get(&m, &a, "test");
    let s = m
        .block_on(
            m.host
                .create_session_at(&a, &checked, CreateOptions::default()),
        )
        .unwrap();
    assert_eq!(started(&m, &s), checked.reference);
}

#[test]
fn a_session_reads_back_the_preset_it_runs_on() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    m.block_on(m.host.put_preset(&a, preset(1, "test:small")))
        .unwrap();
    let opts = CreateOptions {
        model: Some("local:picked".into()),
        ..CreateOptions::default()
    };
    let s = m
        .block_on(m.host.create_session(&a, &PresetId::from("notes"), opts))
        .unwrap();
    // A newer version stored later changes nothing for this session.
    m.block_on(m.host.put_preset(&a, preset(2, "test:other")))
        .unwrap();
    let runs = m.block_on(m.host.session_preset(&a, &s)).unwrap();
    assert_eq!(runs.reference.version, 1);
    assert_eq!(runs.model.title_model.as_deref(), Some("test:small"));
    // The picked model in place of the preset's reply model.
    assert_eq!(runs.model.id, "local:picked");
    // The shell may read it; another app may not.
    let shell = m.caller(&m.shell_token());
    assert!(m.block_on(m.host.session_preset(&shell, &s)).is_ok());
    let other = m.caller(&m.app_token("notes", AppKind::FirstParty));
    let r = m.block_on(m.host.session_preset(&other, &s));
    assert!(matches!(r, Err(HostError::NotFound)), "{:?}", r.map(|_| ()));
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the host takes from the preset store when it starts: a record
//! `put_preset` would have refused runs no session.

use harness_core::*;
use harness_host::*;

fn text(id: &str, version: u32, extra: &str) -> String {
    format!(
        "{extra}id = \"{id}\"\nversion = {version}\n[persona]\nprompt = \"You keep notes.\"\n\
         [model]\nid = \"test:mine\"\n[limits]\ntokens = 1000\nsteps = 4\nwall_ms = 1000\n"
    )
}

/// A host whose preset store already holds `record` for the app `notes`.
fn kept(id: &str, version: u32, text: String) -> (MemoryHost, Caller) {
    let m = MemoryHost::new();
    let record = PresetRecord {
        owner: AppId::from("notes"),
        id: PresetId::from(id),
        version,
        text,
    };
    m.block_on(m.presets.put(&record)).unwrap();
    let a = m.caller(&m.app_token("notes", AppKind::FirstParty));
    (m, a)
}

fn runs_no_session(m: &MemoryHost, a: &Caller, id: &str, path: &str) {
    let id = PresetId::from(id);
    let stored = m.block_on(m.host.get_preset(a, &id)).unwrap();
    assert!(stored.preset.is_none());
    let found = &stored.diagnostics;
    assert!(found.iter().any(|d| d.path == path), "{found:?}");
    let made = m.host.create_session(a, &id, CreateOptions::default());
    assert!(matches!(m.block_on(made), Err(HostError::InvalidPreset(_))));
    let at = m
        .host
        .create_session_at(a, &stored, CreateOptions::default());
    assert!(matches!(m.block_on(at), Err(HostError::InvalidPreset(_))));
}

#[test]
fn a_kept_text_that_names_another_id_runs_no_session() {
    // A session records the id its preset's text names: made from this
    // record it would say `test`, and load on the built-in of that name.
    let (m, a) = kept("mine", 1, text("test", 1, ""));
    runs_no_session(&m, &a, "mine", "id");
    // The same text under the id it names is fine.
    let (m, a) = kept("mine", 1, text("mine", 1, ""));
    let made = m
        .host
        .create_session(&a, &PresetId::from("mine"), CreateOptions::default());
    assert!(m.block_on(made).is_ok());
}

#[test]
fn a_kept_text_that_names_another_version_runs_no_session() {
    let (m, a) = kept("mine", 2, text("mine", 1, ""));
    runs_no_session(&m, &a, "mine", "version");
}

#[test]
fn a_kept_text_over_the_input_bound_runs_no_session() {
    // The prompt it composes is short; the text itself is too long.
    let padding = format!("# {}\n", "x".repeat(MESSAGE_MAX));
    let (m, a) = kept("mine", 1, text("mine", 1, &padding));
    runs_no_session(&m, &a, "mine", "");
}

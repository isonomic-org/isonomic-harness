// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The history of a person's dictations: newest first, a page at a time,
//! and only of the caller's own sessions.

#[path = "captures/bench.rs"]
mod bench;

use bench::*;
use harness_core::senses::errors;
use harness_host::*;

fn list(
    b: &Bench,
    caller: &Caller,
    filter: DictationFilter,
) -> Result<Page<DictationEntry>, HostError> {
    b.m.block_on(b.m.host.list_dictations(caller, filter))
}

fn texts(page: &Page<DictationEntry>) -> Vec<String> {
    let text = |e: &DictationEntry| {
        let d = e.row.delivered.as_ref().and_then(|d| d.text.clone());
        d.unwrap_or_default()
            .trim()
            .trim_end_matches('.')
            .to_lowercase()
    };
    page.items.iter().map(text).collect()
}

/// A bench whose listener hears nothing after a stop.
fn quiet() -> Bench {
    let ear = harness_senses::ScriptedListener::default().with_roles(vec![
        harness_senses::listener::RoleInfo::ready(harness_senses::SpeechRole::Accurate, true),
    ]);
    bench_with(ear, true, "dictation")
}

/// T-DIC-29-1
#[test]
fn list_dictations_newest_first_with_paging() {
    let b = quiet();
    for word in ["one", "two", "three", "four", "five"] {
        let id = b.start().unwrap();
        b.hear(final_(0, 500, word));
        b.m.advance(1_000);
        b.stop(&id, false).unwrap();
    }
    let first = DictationFilter {
        limit: 2,
        ..Default::default()
    };
    let page = list(&b, &b.app, first).unwrap();
    assert_eq!(texts(&page), ["five", "four"]);
    let next = DictationFilter {
        limit: 2,
        cursor: page.next.clone(),
        ..Default::default()
    };
    let page = list(&b, &b.app, next).unwrap();
    assert_eq!(texts(&page), ["three", "two"]);
    let text = DictationFilter {
        text: Some("THR".into()),
        ..Default::default()
    };
    assert_eq!(texts(&list(&b, &b.app, text).unwrap()), ["three"]);
}

/// T-DIC-29-3
#[test]
fn list_dictations_checks_ownership() {
    let b = quiet();
    let id = b.start().unwrap();
    b.hear(final_(0, 500, "mine"));
    b.m.advance(1_000);
    b.stop(&id, false).unwrap();
    let other = b.m.caller(&b.m.app_token("other", AppKind::FirstParty));
    let theirs = DictationFilter {
        sessions: vec![b.s.clone()],
        ..Default::default()
    };
    assert_eq!(code(list(&b, &other, theirs)), errors::CAPTURE_CALLER);
    // Without a name, another app sees none of them; the shell sees all.
    assert!(list(&b, &other, Default::default())
        .unwrap()
        .items
        .is_empty());
    let shell = b.m.caller(&b.m.shell_token());
    assert_eq!(list(&b, &shell, Default::default()).unwrap().items.len(), 1);
}

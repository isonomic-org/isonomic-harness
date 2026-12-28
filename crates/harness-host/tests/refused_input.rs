// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the host refuses to take from an app: an oversized title, an
//! empty message.

use harness_core::*;
use harness_host::*;

fn setup() -> (MemoryHost, Caller, Caller) {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let b = m.caller(&m.app_token("docs", AppKind::FirstParty));
    (m, a, b)
}

fn types(m: &MemoryHost, s: &SessionId) -> Vec<String> {
    m.log(s)
        .iter()
        .map(|e| e.event.type_name().to_owned())
        .collect()
}

fn create(m: &MemoryHost, c: &Caller, preset: &str) -> SessionId {
    m.block_on(
        m.host
            .create_session(c, &PresetId::from(preset), CreateOptions::default()),
    )
    .unwrap()
}

#[test]
fn a_long_title_and_an_empty_message_are_refused() {
    let (m, a, _) = setup();
    let s = create(&m, &a, "test");
    let long = m.host.rename_session(&a, &s, "t".repeat(400_000));
    assert!(matches!(m.block_on(long), Err(HostError::InvalidInput(_))));
    let odd = m.host.rename_session(&a, &s, "two\nlines".into());
    assert!(matches!(m.block_on(odd), Err(HostError::InvalidInput(_))));
    m.block_on(m.host.rename_session(&a, &s, "t".repeat(200)))
        .unwrap();
    let opts = CreateOptions {
        title: Some("t".repeat(201)),
        ..Default::default()
    };
    let made = m.host.create_session(&a, &PresetId::from("test"), opts);
    assert!(matches!(m.block_on(made), Err(HostError::InvalidInput(_))));
    // Nothing to say opens no turn and asks no model.
    let before = m.log(&s).len();
    for content in [vec![], vec![Block::text("  \n ")]] {
        let input = Input {
            content,
            client_ref: None,
            user_action: None,
            screen: false,
        };
        let sent = m.block_on(m.host.send(&a, &s, input));
        assert!(matches!(sent, Err(HostError::InvalidInput(_))), "{sent:?}");
    }
    assert!(m.model.requests.lock().unwrap().is_empty());
    let after: Vec<String> = types(&m, &s).into_iter().skip(before).collect();
    assert!(after.iter().all(|t| t != "user"), "{after:?}");
}

#[test]
fn a_title_the_harness_makes_is_kept_short_and_plain() {
    assert_eq!(Title::tidy("  A\ntitle\t "), "A title");
    let cut = Title::tidy(&"é".repeat(150));
    assert!(cut.len() <= Title::MAX_BYTES && cut.chars().all(|c| c == 'é'));
    // The heuristic title of a first message of very long words.
    let (m, a, _) = setup();
    let s = create(&m, &a, "test");
    m.model.text("Yes.");
    let words = vec!["w".repeat(50_000); 8].join(" ");
    let input = Input {
        content: vec![Block::text(words)],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    m.block_on(m.host.send(&a, &s, input)).unwrap();
    let title = harness_log::history::heuristic_title(&m.log(&s));
    assert!(
        !title.is_empty() && title.len() <= Title::MAX_BYTES,
        "{}",
        title.len()
    );
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reuse hints reach the model client, and the host keeps each loaded
//! session's last step reports for the shell.

use harness_core::*;
use harness_host::scripted::{REPLY, TITLE};
use harness_host::*;

fn turn(m: &MemoryHost, a: &Caller, s: &SessionId, text: &str) {
    let input = Input {
        content: vec![Block::text(text)],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    m.block_on(m.host.send(a, s, input)).unwrap();
}

#[test]
fn step_reports_and_cache_keys_reach_the_shell_and_the_model() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = m
        .block_on(
            m.host
                .create_session(&a, &PresetId::from("test"), CreateOptions::default()),
        )
        .unwrap();
    m.model.text("Hello there.");
    m.model.text("Greeting");
    turn(&m, &a, &s, "Hi");
    m.model.text("Fine, thanks.");
    turn(&m, &a, &s, "How are you?");

    let seen = m.model.seen();
    let keys = |lane: &str| -> Vec<Option<String>> {
        let of = seen.iter().filter(|x| x.lane == lane);
        of.map(|x| x.request.hints.cache_key.clone()).collect()
    };
    let own = Some(s.as_str().to_owned());
    assert_eq!(keys(REPLY), vec![own.clone(), own]);
    let title = format!("{}:title", s.as_str());
    assert!(keys(TITLE)
        .iter()
        .all(|k| k.as_deref() == Some(title.as_str())));
    let replies: Vec<&harness_log::ModelRequest> = seen
        .iter()
        .filter(|x| x.lane == REPLY)
        .map(|x| &x.request)
        .collect();
    assert_eq!(replies[0].hints.stable_prefix, None);
    let parts = 1 + replies[0].tools.len() + replies[0].messages.len();
    assert_eq!(replies[1].hints.stable_prefix, Some(parts as u32));

    // Shell only.
    let err = m.block_on(m.host.step_reports(&a, &s)).unwrap_err();
    assert_eq!(err, HostError::Unauthorized);
    let shell = m.caller(&m.shell_token());
    let reports = m.block_on(m.host.step_reports(&shell, &s)).unwrap();
    // One report per reply step, the one made when its reply was done.
    assert_eq!(reports.len(), 2, "{reports:?}");
    assert!(reports[0].prefix.is_none());
    let second = reports[1].prefix.as_ref().expect("compared with the first");
    assert!(!second.prefix_changed);
    assert_eq!(second.carried as usize, replies[0].messages.len());
    assert!(reports.iter().all(|r| r.input_tokens == Some(100)));
}

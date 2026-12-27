// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The person and the session's browser through the host: only a
//! person's press takes a page over, and the activity lines a page call
//! shows live never reach the log or a model request.

mod web_rig;

use harness_core::*;
use harness_host::user_actions::Target;
use harness_host::*;
use harness_log::history::request_for;
use harness_toolkit::browser::Surface;
use web_rig::*;

const HOME: &str = "https://shop.example.org/";

fn controls(r: &Rig, s: &SessionId) -> Vec<BrowserControl> {
    let log = r.m.log(s).into_iter();
    log.filter_map(|e| match e.event {
        Event::BrowserControl(c) => Some(c),
        _ => None,
    })
    .collect()
}

// T-WEB-22-4
#[test]
fn only_a_user_action_token_starts_a_takeover() {
    let r = rig(false);
    let s = r.create("supervised");
    let open = format!("{{\"url\":\"{HOME}\"}}");
    r.turn(&s, "Open the shop.", &[("page_open", &open)]);
    let host = &r.m.host;
    // A token no press minted, then one minted for another page.
    let forged = harness_policy::UserActionToken("uat_forged".into());
    let other = Target::BrowserTakeOver { page: "p2".into() };
    let elsewhere = r.m.action_token(&r.shell, &s, other);
    for token in [forged, elsewhere] {
        let tried =
            r.m.block_on(host.browser_take_over(&r.shell, &s, "p1", &token));
        assert_eq!(tried, Err(HostError::MissingUserAction));
    }
    assert!(
        controls(&r, &s).is_empty(),
        "a refused takeover writes nothing"
    );
    assert_eq!(r.surface.held(&s), None);

    let target = Target::BrowserTakeOver { page: "p1".into() };
    let token = r.m.action_token(&r.shell, &s, target);
    r.m.block_on(host.browser_take_over(&r.shell, &s, "p1", &token))
        .unwrap();
    let on = BrowserControl {
        page: "p1".into(),
        on: true,
        site: None,
        signed_in: None,
    };
    assert_eq!(controls(&r, &s), [on]);
    assert_eq!(r.surface.held(&s).as_deref(), Some("p1"));
}

// T-WEB-25-2
#[test]
fn activity_lines_do_not_enter_requests() {
    let r = rig(false);
    let s = r.create("trusted");
    let mut sub = r.m.block_on(r.m.host.subscribe(&r.app, &s, 0)).unwrap();
    r.m.model.requests.lock().unwrap().clear();
    let open = format!("{{\"url\":\"{HOME}\"}}");
    r.turn(&s, "Open the shop.", &[("page_open", &open)]);
    let opened = r.results(&s).pop().unwrap();
    let go = ref_in(&opened, "Go");
    let click = format!("{{\"page\":\"p1\",\"ref\":\"{go}\",\"action\":\"click\"}}");
    r.turn(
        &s,
        "Search, then read.",
        &[("page_act", &click), ("page_read", "{\"page\":\"p1\"}")],
    );
    while r.asked(&s).len() > r.results(&s).len() - 1 {
        r.allow(&s, None);
    }
    r.m.host.tick();
    assert_eq!(r.results(&s).len(), 3);

    // The lines were shown live, before and after each call.
    let lines: Vec<String> = sub
        .deltas()
        .into_iter()
        .filter(|d| d.kind == DeltaKind::Activity)
        .map(|d| d.text)
        .collect();
    assert!(lines.iter().any(|l| l.starts_with("Clicking")), "{lines:?}");
    assert!(lines.iter().any(|l| l.ends_with(": done")), "{lines:?}");

    // None is in the log, and each request rebuilt from it is the one the
    // model was sent, byte for byte, with no activity line in it.
    let log = r.m.log(&s);
    let logged = serde_json::to_string(&log).unwrap();
    assert!(!logged.contains("Clicking"));
    let sent = r.m.model.requests.lock().unwrap().clone();
    let steps: Vec<StepId> = log
        .iter()
        .filter(|e| matches!(e.event, Event::StepStart(_)))
        .filter_map(|e| e.step.clone())
        .collect();
    assert_eq!(steps.len(), sent.len());
    for (step, sent) in steps.iter().zip(&sent) {
        let rebuilt = request_for(&log, step).unwrap();
        let wire = serde_json::to_string(&rebuilt).unwrap();
        assert_eq!(wire, serde_json::to_string(sent).unwrap(), "{step:?}");
        assert!(!wire.contains("Clicking"));
    }
}

/// The person's refused sites: only a press replaces them, and then
/// both kits refuse the sites, in a session already open.
#[test]
fn only_a_press_replaces_the_refused_sites_and_both_kits_follow() {
    let r = rig(false);
    let s = r.create("supervised");
    let host = &r.m.host;
    let deny = vec!["example.org".to_owned()];
    let forged = harness_policy::UserActionToken("uat_forged".into());
    let tried =
        r.m.block_on(host.set_web_deny(&r.shell, &s, deny.clone(), &forged));
    assert_eq!(tried, Err(HostError::MissingUserAction));
    let before = r.m.log(&s).len();
    let open = format!("{{\"url\":\"{HOME}\"}}");
    r.turn(&s, "Open the shop.", &[("page_open", &open)]);
    assert_eq!(code(&r.results(&s)[0]), None, "not refused yet");
    assert!(r.m.log(&s).len() > before);

    let token = r.m.action_token(&r.shell, &s, Target::WebDeny);
    r.m.block_on(host.set_web_deny(&r.shell, &s, deny, &token))
        .unwrap();
    let again = "{\"url\":\"https://shop.example.org/results\",\"page\":\"p1\"}";
    r.turn(&s, "Open the results.", &[("page_open", again)]);
    let tea = "{\"url\":\"https://example.org/tea\"}";
    r.turn(&s, "Read about tea.", &[("read_url", tea)]);
    let done = r.results(&s);
    assert_eq!(code(&done[1]), Some("browser.site_blocked"));
    assert_eq!(code(&done[2]), Some("web.site_blocked"));
    assert_eq!(r.asked(&s).len(), 0);
}

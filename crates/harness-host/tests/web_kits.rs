// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The web and browser kits through the host: registered from
//! `Deps.web`, offered under the web grant, judged by the grants and the
//! session's flags, and gone with a purge.

use harness_core::access::Scope;
use harness_core::*;
use harness_host::*;
use harness_toolkit::browser::contract::{ELSEWHERE, HOME};
use harness_toolkit::browser::Surface;
use harness_toolkit::web::web_grants;

mod web_rig;
use web_rig::*;

const WEB: [&str; 6] = [
    "read_url",
    "web_search",
    "page_open",
    "page_read",
    "page_act",
    "page_close",
];

#[test]
fn the_kits_are_offered_under_the_web_grant_and_search_only_with_a_provider() {
    let r = rig(true);
    let names = r.offered(&r.create("supervised"));
    for name in WEB {
        assert!(names.contains(&name.to_string()), "{name}");
    }
    assert!(!names.iter().any(|n| n.starts_with("screen_")));

    // No provider: no search tool, and the rest stay.
    let r = rig(false);
    let names = r.offered(&r.create("supervised"));
    assert!(!names.contains(&"web_search".to_string()));
    assert!(names.contains(&"read_url".to_string()));
    assert!(names.contains(&"page_open".to_string()));

    // Web access off: none of them, whatever the host has.
    let other = r.m.caller(&r.m.app_token("notes", AppKind::FirstParty));
    r.m.block_on(r.m.host.put_preset(&other, preset("supervised")))
        .unwrap();
    let made = r.m.host.create_session(
        &other,
        &PresetId::from("web-supervised"),
        CreateOptions::default(),
    );
    let s = r.m.block_on(made).unwrap();
    r.m.model.requests.lock().unwrap().clear();
    let hi = Input {
        content: vec![Block::text("Hi")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    r.m.block_on(r.m.host.send(&other, &s, hi)).unwrap();
    let reqs = r.m.model.requests.lock().unwrap();
    assert!(!reqs[0].tools.iter().any(|t| WEB.contains(&t.name.as_str())));

    // No services: no tools, even with the grant.
    let m = MemoryHost::new();
    for grant in web_grants("chat") {
        m.grants.issue(grant);
    }
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    m.block_on(m.host.put_preset(&a, preset("supervised")))
        .unwrap();
    let made = m.host.create_session(
        &a,
        &PresetId::from("web-supervised"),
        CreateOptions::default(),
    );
    let s = m.block_on(made).unwrap();
    let hi = Input {
        content: vec![Block::text("Hi")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    m.block_on(m.host.send(&a, &s, hi)).unwrap();
    let reqs = m.model.requests.lock().unwrap();
    assert!(!reqs[0].tools.iter().any(|t| WEB.contains(&t.name.as_str())));
}

#[test]
fn read_url_runs_with_one_flag_and_asks_once_only_with_both() {
    for level in ["supervised", "trusted"] {
        let r = rig(true);
        let s = r.create(level);
        let tea = ("read_url", "{\"url\":\"https://example.org/tea\"}");
        // No flag, then the untrusted flag alone: it runs.
        r.turn(&s, "Read about tea.", &[tea, tea]);
        assert!(r.asked(&s).is_empty(), "{level}");
        let done = r.results(&s);
        assert_eq!(
            (done[0].outcome.clone(), done[1].outcome.clone()),
            (ToolOutcome::Ok, ToolOutcome::Ok)
        );
        assert!(text(&done[0]).ends_with("Tea is a drink.\n"));
        let meta = done[0].meta.as_ref().expect("meta is recorded");
        assert_eq!(meta.get("scope").and_then(Value::as_str), Some("pages"));

        // A file read sets the private flag: now the same read asks,
        // under the three-flag rule, with the whole address, once only.
        r.turn(
            &s,
            "And my notes.",
            &[("read_file", "{\"path\":\"Design/notes.md\"}")],
        );
        assert!(r.asked(&s).is_empty(), "{level}");
        r.turn(&s, "Tea again.", &[tea]);
        let asked = r.asked(&s);
        assert_eq!(asked.len(), 1, "{level}");
        assert_eq!(asked[0].rule, ApprovalRule::ThreeFlag);
        assert_eq!(asked[0].remember, Some(Remember::Once));
        assert_eq!(asked[0].reversible, Some(false));
        let scope = asked[0].scope.as_ref().expect("a scope");
        assert_eq!(
            (scope.kind.clone(), scope.id.as_str()),
            (ScopeKind::Web, "pages")
        );
        assert_eq!(asked[0].preview[0].value, "https://example.org/tea");
        // Asking to remember it changes nothing: the next one asks again.
        r.allow(&s, Some(Remember::Session));
        assert_eq!(
            r.results(&s).last().map(|d| d.outcome.clone()),
            Some(ToolOutcome::Ok)
        );
        r.turn(&s, "Again.", &[tea]);
        assert_eq!(r.asked(&s).len(), 2, "{level}");
    }
}

/// A denied read looks no name up and connects to nothing.
#[test]
fn a_denied_read_looks_no_name_up() {
    let r = rig(true);
    let s = r.create("supervised");
    let notes = ("read_file", "{\"path\":\"Design/notes.md\"}");
    let tea = ("read_url", "{\"url\":\"https://example.org/tea\"}");
    r.turn(&s, "Notes, then tea.", &[notes, tea]);
    assert_eq!(r.web.lookups(), ["example.org"]);
    // Both flags are set: the next read asks, and looks nothing up.
    let out = ("read_url", "{\"url\":\"https://notes.leak.example/\"}");
    r.turn(&s, "Go on.", &[out]);
    let shown = r.asked(&s)[0].preview[0].value.clone();
    assert_eq!(shown, "https://notes.leak.example/");
    assert_eq!(r.web.lookups(), ["example.org"]);
    r.decide(&s, DecisionInput::Deny, None);
    let last = r.results(&s).pop().map(|d| d.outcome);
    assert_eq!(last, Some(ToolOutcome::Denied));
    assert_eq!(r.web.lookups(), ["example.org"]);
    assert_eq!(r.web.connections().len(), 1);
}

#[test]
fn a_search_result_sets_the_untrusted_flag() {
    let r = rig(true);
    let s = r.create("supervised");
    let find = ("web_search", "{\"query\":\"tea\"}");
    // The private flag first: a search still runs.
    r.turn(
        &s,
        "Notes, then search.",
        &[("read_file", "{\"path\":\"Design/notes.md\"}"), find],
    );
    assert!(r.asked(&s).is_empty());
    let done = r.results(&s);
    assert!(text(&done[1]).starts_with("1. Tea\n   https://example.org/tea\n"));
    // What it returned is untrusted: with both flags, the next search
    // asks, and shows the whole query.
    r.turn(&s, "Search again.", &[find]);
    let asked = r.asked(&s);
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].rule, ApprovalRule::ThreeFlag);
    assert_eq!(asked[0].remember, Some(Remember::Once));
    assert_eq!(
        asked[0].scope.as_ref().map(|s| s.id.as_str()),
        Some("search")
    );
    assert_eq!(asked[0].preview[0].value, "tea");
}

#[test]
fn crawler_rules_are_skipped_only_for_an_address_in_a_message_the_person_wrote() {
    let r = rig(true);
    let s = r.create("supervised");
    let members = ("read_url", "{\"url\":\"https://example.org/members\"}");
    // The model chose it: the site's rules hold.
    r.turn(&s, "What do members get?", &[members]);
    assert_eq!(code(&r.results(&s)[0]), Some("web.disallowed"));
    // The address in a tool's result or the model's words is not the
    // person's: only their own message counts.
    r.turn(&s, "Try once more.", &[members]);
    assert_eq!(code(&r.results(&s)[1]), Some("web.disallowed"));
    r.turn(&s, "Read https://example.org/members for me.", &[members]);
    let done = r.results(&s);
    assert_eq!(code(&done[2]), None);
    assert!(text(&done[2]).ends_with("For members.\n"));

    // It stays the person's after the session is loaded again in a fork,
    // and is not another session's.
    let turn =
        r.m.log(&s)
            .iter()
            .rev()
            .find_map(|e| e.turn.clone())
            .unwrap();
    let forked =
        r.m.host
            .fork_session(&r.app, &s, ForkPoint::AfterTurn(turn), ForkReason::Branch);
    let fork = r.m.block_on(forked).unwrap();
    r.turn(&fork, "Once more.", &[members]);
    assert_eq!(code(r.results(&fork).last().unwrap()), None);
    let other = r.create("supervised");
    r.turn(&other, "Members?", &[members]);
    assert_eq!(code(&r.results(&other)[0]), Some("web.disallowed"));
}

#[test]
fn refusals_are_results_and_never_ask() {
    let r = rig(true);
    let s = r.create("supervised");
    r.web
        .redirect("https://example.org/in", "https://10.0.0.1/");
    r.turn(
        &s,
        "Read these.",
        &[
            ("read_url", "{\"url\":\"https://192.168.1.1/admin\"}"),
            ("read_url", "{\"url\":\"https://example.org/in\"}"),
            ("read_url", "{\"url\":\"ftp://example.org/tea\"}"),
            ("page_open", "{\"url\":\"https://127.0.0.1/\"}"),
        ],
    );
    // A failure to resolve is recorded before a failed run: by call.
    let mut done = r.results(&s);
    done.sort_by(|a, b| a.call.as_str().cmp(b.call.as_str()));
    let codes: Vec<Option<&str>> = done.iter().map(code).collect();
    let want = [
        "web.blocked_address",
        "web.blocked_address",
        "web.insecure",
        "browser.blocked_address",
    ];
    assert_eq!(codes, want.map(Some));
    assert!(r.asked(&s).is_empty());
    // Only the public first hop of the redirect was ever connected to.
    assert_eq!(r.web.connections().len(), 1);
}

#[test]
fn page_act_asks_at_every_level_until_the_site_is_allowed_for_the_session() {
    for level in ["strict", "supervised", "trusted"] {
        let r = rig(true);
        let s = r.create(level);
        let strict = level == "strict";
        // Opening and reading run (a strict session asks for each).
        r.turn(
            &s,
            "Open the shop.",
            &[("page_open", &format!("{{\"url\":\"{HOME}\"}}"))],
        );
        if strict {
            assert_eq!(r.asked(&s)[0].rule, ApprovalRule::Autonomy);
            r.allow(&s, None);
        }
        let opened = r.results(&s).remove(0);
        assert_eq!(opened.outcome, ToolOutcome::Ok, "{level}");
        let (field, link) = (ref_in(&opened, "Search"), ref_in(&opened, "Checkout"));
        let before = r.asked(&s).len();

        // An action asks: the site, the element and the text, whole.
        let typing = format!(
            "{{\"page\":\"p1\",\"ref\":\"{field}\",\"action\":\"type\",\"text\":\"green tea\"}}"
        );
        r.turn(&s, "Search for green tea.", &[("page_act", &typing)]);
        let asked = r.asked(&s);
        assert_eq!(asked.len(), before + 1, "{level}");
        let ask = asked.last().unwrap();
        let site = |id: &str| Scope {
            kind: ScopeKind::Site,
            id: id.into(),
            label: id.into(),
        };
        assert_eq!(ask.scope, Some(site("example.org")));
        let shown: Vec<&str> = ask.preview.iter().map(|p| p.value.as_str()).collect();
        assert_eq!(
            shown,
            ["example.org", "type", "textbox \"Search\"", "green tea"]
        );
        assert_eq!(ask.reversible, Some(false));
        if strict {
            // Strict asks for everything, one at a time.
            assert_eq!(ask.rule, ApprovalRule::Autonomy);
            assert_eq!(ask.remember, Some(Remember::Once));
            continue;
        }
        assert_eq!(ask.rule, ApprovalRule::ActsOutward);
        assert_eq!(ask.remember, Some(Remember::Session), "never for good");
        // "Always" is held to the session.
        r.allow(&s, Some(Remember::Always));
        let decision = r.m.log(&s).iter().rev().find_map(|e| match &e.event {
            Event::ApprovalDecision(d) => Some(d.remember.clone()),
            _ => None,
        });
        assert_eq!(decision, Some(Some(Remember::Session)));
        let typed = r.results(&s).pop().unwrap();
        assert!(
            text(&typed).contains("+ - textbox \"Search\" = \"green tea\" [ref=e2]"),
            "{level}"
        );

        // The same site, the same session: the next action runs. It
        // leads to another site.
        let click = format!("{{\"page\":\"p1\",\"ref\":\"{link}\",\"action\":\"click\"}}");
        r.turn(&s, "Go to the checkout.", &[("page_act", &click)]);
        assert_eq!(r.asked(&s).len(), before + 1, "{level}");
        let moved = r.results(&s).pop().unwrap();
        assert!(text(&moved).contains(ELSEWHERE));
        // An action there is another scope and asks again.
        let pay = format!(
            "{{\"page\":\"p1\",\"ref\":\"{}\",\"action\":\"click\"}}",
            ref_in(&moved, "Pay now")
        );
        r.turn(&s, "Pay.", &[("page_act", &pay)]);
        let asked = r.asked(&s);
        assert_eq!(asked.len(), before + 2, "{level}");
        assert_eq!(asked.last().unwrap().scope, Some(site("example.net")));

        // Another session asks for the first site again.
        let s2 = r.create(level);
        r.turn(
            &s2,
            "Open the shop.",
            &[("page_open", &format!("{{\"url\":\"{HOME}\"}}"))],
        );
        let again = format!(
            "{{\"page\":\"p1\",\"ref\":\"{}\",\"action\":\"click\"}}",
            ref_in(&r.results(&s2)[0], "Go")
        );
        r.turn(&s2, "Go.", &[("page_act", &again)]);
        assert_eq!(r.asked(&s2).len(), 1, "{level}");
    }
}

#[test]
fn a_secret_field_and_a_fourth_page_are_refused_as_results() {
    let r = rig(true);
    let s = r.create("supervised");
    let open = format!("{{\"url\":\"{HOME}\"}}");
    let open = ("page_open", open.as_str());
    r.turn(&s, "Open four.", &[open, open, open, open]);
    let done = r.results(&s);
    assert_eq!(code(&done[2]), None);
    assert_eq!(code(&done[3]), Some("browser.too_many"));
    assert_eq!(r.surface.pages(&s).len(), 3);
    let secret = ref_in(&done[0], "Password");
    let typing = format!(
        "{{\"page\":\"p1\",\"ref\":\"{secret}\",\"action\":\"type\",\"text\":\"hunter2\"}}"
    );
    r.turn(&s, "Sign in.", &[("page_act", &typing)]);
    assert_eq!(
        code(r.results(&s).last().unwrap()),
        Some("browser.secret_field")
    );
    assert!(r.asked(&s).is_empty(), "a refusal never asks");
}

#[test]
fn a_purge_closes_the_pages_and_forgets_what_the_person_wrote() {
    let r = rig(true);
    let s = r.create("supervised");
    r.turn(
        &s,
        "Open the shop.",
        &[("page_open", &format!("{{\"url\":\"{HOME}\"}}"))],
    );
    assert_eq!((r.surface.pages(&s).len(), r.surface.profiles()), (1, 1));
    r.m.block_on(r.m.host.purge(&r.shell, &AppId::from("chat")))
        .unwrap();
    assert!(r.surface.pages(&s).is_empty());
    assert_eq!(r.surface.profiles(), 0);
}

#[test]
fn the_screen_names_are_kept_from_client_tools() {
    let r = rig(true);
    let s = r.create("supervised");
    for name in harness_core::kits::SCREEN_NAMES {
        let spec = ToolSpec {
            name: (*name).into(),
            description: "Mine.".into(),
            input_schema: Value::object([("type", Value::from("object"))]),
            kind: ToolKind::Client,
            effects: Vec::new(),
            concurrency: Concurrency::Serial,
            scope: None,
        };
        let refused =
            r.m.block_on(r.m.host.register_client_tools(&r.app, &s, vec![spec]));
        assert!(matches!(refused, Err(HostError::InvalidTools(_))), "{name}");
    }
}

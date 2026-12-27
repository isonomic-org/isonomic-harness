// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The web kit's policy through the host: refused sites never ask,
//! approved reads stay on their site, who chose an address survives a
//! reload, searches ask with their words, and saves ask every time.

mod web_rig;

use harness_core::*;
use harness_host::*;
use std::sync::Arc;
use web_rig::*;

const TEA: (&str, &str) = ("read_url", "{\"url\":\"https://example.org/tea\"}");

/// Set both flags of `s`: a page read (outside content), then a file
/// read (private data). Any ask on the way is allowed.
fn both_flags(r: &Rig, s: &SessionId) {
    r.turn(s, "Read about tea.", &[TEA]);
    r.turn(
        s,
        "And my notes.",
        &[("read_file", "{\"path\":\"Design/notes.md\"}")],
    );
    while r.results(s).len() < 2 {
        r.allow(s, None);
    }
}

/// `effect` on the linked folder Design for `chat`, without asking first.
fn folder_grant(effect: Effect) -> harness_toolkit::Standing {
    harness_toolkit::Standing {
        app: AppId::from("chat"),
        effect,
        scope: harness_core::access::Scope {
            kind: ScopeKind::Folder,
            id: "f1".into(),
            label: "Design".into(),
        },
        ask_first: false,
    }
}

fn asked_for(r: &Rig, s: &SessionId, call: &str) -> Vec<ApprovalRequest> {
    let mine = |a: &ApprovalRequest| a.call.as_ref().is_some_and(|c| c.as_str() == call);
    r.asked(s).into_iter().filter(mine).collect()
}

fn last_call(r: &Rig, s: &SessionId) -> String {
    r.m.log(s)
        .into_iter()
        .rev()
        .find_map(|e| match e.event {
            Event::ToolCall(c) => Some(c.call.as_str().to_owned()),
            _ => None,
        })
        .expect("a call")
}

// T-WEB-03-2
#[test]
fn denied_site_is_refused_before_any_ask() {
    let r = rig_with(false, "[web]\ndeny = [\"example.org\"]\n", false);
    let s = r.create("strict");
    r.web.serve("https://news.example.org/a", "News", "News.\n");
    let lookups = r.web.lookups().len();
    let news = ("read_url", "{\"url\":\"https://news.example.org/a\"}");
    r.turn(&s, "Read the news.", &[news]);
    let call = last_call(&r, &s);
    let done = r.results(&s).pop().expect("a result");
    assert_eq!(code(&done), Some("web.site_blocked"));
    assert!(asked_for(&r, &s, &call).is_empty());
    assert_eq!(r.web.lookups().len(), lookups);
}

// T-WEB-05-2
#[test]
fn approved_read_does_not_follow_a_cross_site_redirect() {
    let r = rig(false);
    let s = r.create("supervised");
    both_flags(&r, &s);
    r.web.redirect("https://a.example/x", "https://b.example/y");
    r.web.serve("https://b.example/y", "B", "Elsewhere.\n");
    r.turn(
        &s,
        "Read it.",
        &[("read_url", "{\"url\":\"https://a.example/x\"}")],
    );
    let call = last_call(&r, &s);
    let asked = asked_for(&r, &s, &call);
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].preview[0].value, "https://a.example/x");
    r.allow(&s, Some(Remember::Once));
    let done = r.results(&s).pop().expect("a result");
    assert_eq!(code(&done), Some("web.redirected"));
    let to_b = r
        .asked(&s)
        .iter()
        .any(|a| a.preview.iter().any(|p| p.value.contains("b.example")));
    assert!(!to_b);
    assert!(r.web.connections().iter().all(|(h, _)| h != "b.example"));
}

// T-WEB-08-3
#[test]
fn chosen_by_survives_a_reload() {
    let r = rig(false);
    let s = r.create("supervised");
    r.web.serve("https://example.org/a", "A", "Chosen.\n");
    let a = ("read_url", "{\"url\":\"https://example.org/a\"}");
    r.turn(&s, "Please read https://example.org/a", &[a]);
    let first = r.results(&s).pop().expect("a result");
    let chosen = |d: &ToolResult| d.meta.as_ref().and_then(|m| m.get("chosen_by")).cloned();
    assert_eq!(chosen(&first), Some(Value::from("person")));
    let tooled = |q: &&harness_log::ModelRequest| !q.tools.is_empty();
    let before =
        r.m.model
            .requests
            .lock()
            .unwrap()
            .iter()
            .rfind(tooled)
            .cloned();
    let before = before.expect("a request");

    // The host starts again over the same store and the same services.
    let (store, presets) = (r.m.store.clone(), r.m.presets.clone());
    let web = harness_toolkit::WebKit::with_files(r.web.clone(), None, Some(r.files.clone()), None);
    let browser = harness_toolkit::BrowserKit::new(r.surface.clone());
    let after = MemoryHost::builder()
        .restarted(store, presets)
        .kit(harness_toolkit::FilesKit::new(r.files.clone()))
        .kit(web)
        .kit(Arc::new(browser))
        .build();
    for grant in harness_toolkit::web::web_grants("chat") {
        after.grants.issue(grant);
    }
    after.grants.issue(folder_grant(Effect::ReadsPrivateData));
    let app = after.caller(&after.app_token("chat", AppKind::FirstParty));
    after.model.calls(&[a]);
    let input = Input {
        content: vec![Block::text("Once more.")],
        client_ref: None,
        user_action: None,
    };
    after.block_on(after.host.send(&app, &s, input)).unwrap();
    let again: Vec<ToolResult> = after
        .log(&s)
        .into_iter()
        .filter_map(|e| match e.event {
            Event::ToolResult(d) => Some(d),
            _ => None,
        })
        .collect();
    assert_eq!(
        chosen(again.last().expect("a result")),
        Some(Value::from("person"))
    );
    let rebuilt = after
        .model
        .requests
        .lock()
        .unwrap()
        .iter()
        .find(tooled)
        .cloned();
    let rebuilt = rebuilt.expect("a request");
    let n = before.messages.len();
    assert_eq!(
        format!("{:?}", &rebuilt.messages[..n]),
        format!("{:?}", before.messages)
    );
    assert_eq!(
        format!("{:?}", rebuilt.tools),
        format!("{:?}", before.tools)
    );
}

// T-WEB-10-4
#[test]
fn search_asks_with_the_query_when_both_flags_are_set() {
    let r = rig(true);
    let s = r.create("supervised");
    both_flags(&r, &s);
    let q = ("web_search", "{\"query\":\"quarterly numbers acme\"}");
    r.turn(&s, "Look it up.", &[q]);
    let call = last_call(&r, &s);
    let asked = asked_for(&r, &s, &call);
    assert_eq!(asked.len(), 1);
    let row = asked[0]
        .preview
        .iter()
        .find(|p| p.label == "Search for")
        .expect("the row");
    assert_eq!(row.value, "quarterly numbers acme");
    assert_eq!(asked[0].remember, Some(Remember::Once));
}

// T-WEB-13-3
#[test]
fn save_url_asks_every_time_and_denied_sends_nothing() {
    let r = rig_with(false, "", true);
    r.m.grants.issue(folder_grant(Effect::ModifiesData));
    let s = r.create("supervised");
    r.web.serve_raw(
        "https://files.example/report.pdf",
        Some("application/pdf"),
        1000,
        true,
    );
    let save = (
        "save_url",
        "{\"url\":\"https://files.example/report.pdf\",\"path\":\"Design/report.pdf\"}",
    );
    let lookups = r.web.lookups().len();
    for n in 1..=2 {
        r.turn(&s, "Save it.", &[save]);
        let asked = r.asked(&s);
        if asked.len() != n {
            panic!("{:?}", r.results(&s));
        }
        assert_eq!(asked.len(), n);
        let labels: Vec<&str> = asked[n - 1]
            .preview
            .iter()
            .map(|p| p.label.as_str())
            .collect();
        assert_eq!(labels, ["Address", "Folder", "File name", "Limit"]);
        r.decide(&s, DecisionInput::Deny, None);
    }
    assert_eq!(r.web.lookups().len(), lookups);
}

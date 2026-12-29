// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! kits-web: the web kit under the web grant. A search and a page read
//! run; a private address and a redirect to one fail as results; after a
//! file read sets the private flag, a page read asks under the three-flag
//! rule and offers "once" only, and a search asks the same way and is
//! denied.
//!
//! Also what kits-web and kits-browser share: the seed the web results
//! come from, and small builders. harness-toolkit's tests replay every
//! recorded call over the seed to check the results.

use super::build::*;
use super::kits_files;
use crate::recorder::{Ctx, Recorder};
use harness_core::access::{PreviewItem, Scope};
use harness_core::kits::{kit_spec, FILES_SPECS, WEB_SPECS};
use harness_core::*;

/// The pages the fake web serves, as (address, title, text).
pub const PAGES: &[(&str, &str, &str)] = &[(
    "https://tea.example.org/green",
    "Green tea",
    "Green tea is steamed, not fired.\nBrew it at 80 degrees for two minutes.\n",
)];

/// Redirects, as (from, to).
pub const REDIRECTS: &[(&str, &str)] =
    &[("https://tea.example.org/admin", "https://192.168.1.1/admin")];

/// What the search provider knows, as (title, address, snippet).
pub const HITS: &[(&str, &str, &str)] = &[
    (
        "Green tea",
        "https://tea.example.org/green",
        "Green tea is steamed, not fired.",
    ),
    (
        "Tea ware",
        "https://pots.example.org/",
        "Teapots for green tea.",
    ),
];

/// The result cap the sessions' tools were given.
pub const CAP: usize = 8 * 1024;

pub(super) fn spec(name: &str) -> ToolSpec {
    kit_spec(name)
        .map(|s| s.tool_spec())
        .unwrap_or_else(|| panic!("{name} is a kit tool"))
}

pub(super) fn object<const N: usize>(pairs: [(&str, &str); N]) -> Value {
    Value::object(pairs.map(|(k, v)| (k, Value::from(v))))
}

pub(super) fn items<const N: usize>(pairs: [(&str, &str); N]) -> Vec<PreviewItem> {
    pairs
        .map(|(label, value)| PreviewItem {
            label: label.into(),
            value: value.into(),
        })
        .to_vec()
}

/// A scope: the web's pages or search, or a site.
pub(super) fn scope(kind: ScopeKind, id: &str) -> Scope {
    let label = match (&kind, id) {
        (ScopeKind::Web, "search") => "Web search",
        (ScopeKind::Web, _) => "Web pages",
        _ => id,
    };
    Scope {
        kind,
        id: id.into(),
        label: label.into(),
    }
}

/// A user turn's first step, with the tools offered on the session's
/// first. `folders` puts the linked folders on the context record, as a
/// session that offers a folder tool has them.
pub(super) fn open(
    r: &mut Recorder,
    s: &mut Ctx,
    says: &str,
    first: Option<Vec<ToolSpec>>,
    folders: bool,
) {
    r.turn(s, Cause::User, None);
    r.user(s, says);
    let folders = match folders {
        true => kits_files::folders(),
        false => Vec::new(),
    };
    r.context_with(s, None, folders);
    r.step(s, Purpose::Reply, first);
    r.reply(s, text("Let me look."), StopReason::ToolUse, None);
}

/// The next step of a turn, after the calls of the one before.
pub(super) fn again(r: &mut Recorder, s: &mut Ctx) {
    r.end_step(s, StepOutcome::ToolCalls);
    r.step(s, Purpose::Reply, None);
    r.reply(s, text("One more step."), StopReason::ToolUse, None);
}

pub(super) use super::kits_files::close;

/// A call that ran, with its text and its meta.
pub(super) fn ran(
    r: &mut Recorder,
    s: &mut Ctx,
    id: &str,
    tool: &str,
    input: Value,
    out: &str,
    meta: Value,
) {
    r.call(s, call(id, &spec(tool), input, None));
    finished(r, s, id, out, meta);
}

/// The successful result of a call already recorded.
pub(super) fn finished(r: &mut Recorder, s: &mut Ctx, id: &str, out: &str, meta: Value) {
    let done = ToolResult {
        meta: Some(meta),
        ..result(id, ToolOutcome::Ok, text(out))
    };
    r.result(s, done, 40);
}

/// A call that failed, before or as it ran: a readable result, no meta.
pub(super) fn failed(
    r: &mut Recorder,
    s: &mut Ctx,
    id: &str,
    tool: &str,
    input: Value,
    error: (&str, &str),
) {
    let (code, message) = error;
    let done = ToolResult {
        error: Some(ErrorInfo::new(code, message)),
        ..result(id, ToolOutcome::Error, text(message))
    };
    r.call(s, call(id, &spec(tool), input, None));
    r.result(s, done, 0);
}

/// A call that asks.
pub(super) struct Ask<'a> {
    pub id: &'a str,
    pub tool: &'a str,
    pub input: Value,
    pub rule: ApprovalRule,
    pub scope: Scope,
    pub preview: Vec<PreviewItem>,
    pub remember: Remember,
}

/// Record a call that asks and the person's answer, remembering `kept`.
/// A denial's result is recorded too; an allowed call's result follows
/// with [`finished`].
pub(super) fn asked(
    r: &mut Recorder,
    s: &mut Ctx,
    ask: Ask<'_>,
    decision: Decision,
    kept: Option<Remember>,
) {
    let tool = spec(ask.tool);
    r.call(s, call(ask.id, &tool, ask.input.clone(), None));
    let approval = ApprovalId::new(r.id("apv"));
    let input = serde_json::to_string(&ask.input).unwrap_or_default();
    r.emit(
        s,
        Event::ApprovalRequest(ApprovalRequest {
            approval: approval.clone(),
            call: Some(CallId::from(ask.id)),
            summary: format!("{} {input}", ask.tool),
            rule: ask.rule,
            effects: tool.effects.clone(),
            expires_at: Some(r.now() + 300_000),
            scope: Some(ask.scope),
            preview: ask.preview,
            reversible: Some(false),
            remember: Some(ask.remember),
            confirm: None,
            calls: Vec::new(),
        }),
    );
    r.advance(3_000);
    let denied = decision == Decision::Deny;
    r.emit(
        s,
        Event::ApprovalDecision(ApprovalDecision {
            approval,
            decision,
            basis: Basis::User,
            by: by(DeciderScope::Shell, None),
            answer: None,
            reason: None,
            remember: kept,
        }),
    );
    if denied {
        let words = "The person denied this action. Do not retry it unless they ask.";
        r.result(s, result(ask.id, ToolOutcome::Denied, text(words)), 0);
    }
}

fn read_meta(address: &str) -> Value {
    Value::object([
        ("scope", Value::from("pages")),
        ("backend", Value::from("host")),
        ("address", Value::from(address)),
        ("part", Value::from(1u64)),
        ("parts", Value::from(1u64)),
        ("chosen_by", Value::from("model")),
        ("redirects", Value::from(0u64)),
        ("cached", Value::from(false)),
        ("cut", Value::from(false)),
    ])
}

/// The fixture's events.
pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "chat", Profile::Standard);
    let offered: Vec<ToolSpec> = FILES_SPECS
        .iter()
        .filter(|k| k.core)
        .chain(WEB_SPECS.iter().filter(|k| k.core))
        .map(|k| k.tool_spec())
        .collect();
    let green = "https://tea.example.org/green";
    let page = "Green tea\nhttps://tea.example.org/green\nGreen tea is steamed, not fired.\nBrew it at 80 degrees for two minutes.\n";

    // Turn 1: a search and a page read run under the web grant.
    open(
        &mut r,
        &mut s,
        "How should I brew green tea?",
        Some(offered),
        true,
    );
    ran(
        &mut r,
        &mut s,
        "cal_0001",
        "web_search",
        object([("query", "green tea")]),
        "1. Green tea\n   https://tea.example.org/green\n   Green tea is steamed, not fired.\n2. Tea ware\n   https://pots.example.org/\n   Teapots for green tea.\n",
        Value::object([
            ("scope", Value::from("search")),
            ("backend", Value::from("host")),
            ("query", Value::from("green tea")),
            ("results", Value::from(2u64)),
            ("recent_applied", Value::from(false)),
        ]),
    );
    again(&mut r, &mut s);
    ran(
        &mut r,
        &mut s,
        "cal_0002",
        "read_url",
        object([("url", green)]),
        page,
        read_meta(green),
    );
    close(
        &mut r,
        &mut s,
        "Brew green tea at 80 degrees for two minutes.",
    );

    // Turn 2: a private address, and a redirect to one, are refused.
    open(
        &mut r,
        &mut s,
        "Can you read my router's page, or the tea site's admin page?",
        None,
        true,
    );
    let private =
        "192.168.1.1 is a private or local address, which is never read. Use a public address.";
    failed(
        &mut r,
        &mut s,
        "cal_0003",
        "read_url",
        object([("url", "https://192.168.1.1/")]),
        ("web.blocked_address", private),
    );
    failed(
        &mut r,
        &mut s,
        "cal_0004",
        "read_url",
        object([("url", "https://tea.example.org/admin")]),
        ("web.blocked_address", private),
    );
    close(&mut r, &mut s, "I cannot read either: private and local addresses are never read, and the admin page leads to one.");

    // Turn 3: a file read sets the private flag.
    open(
        &mut r,
        &mut s,
        "What does the brief in Design say?",
        None,
        true,
    );
    kits_files::ok_with(
        &mut r,
        &mut s,
        "cal_0005",
        "read_file",
        object([("path", "Design/brief.md")]),
        "Design/brief.md, lines 1 to 5 of 5.\nBrief\n\nGoal: a calmer home screen.\nOwner: Sam\nReview: Friday\n",
        &kits_files::shown("m1", 1, 5, 5),
    );
    close(&mut r, &mut s, "The brief's goal is a calmer home screen.");

    // Turn 4: with both flags set, the same read asks, and offers once.
    open(&mut r, &mut s, "Read the tea page once more.", None, true);
    asked(
        &mut r,
        &mut s,
        Ask {
            id: "cal_0006",
            tool: "read_url",
            input: object([("url", green)]),
            rule: ApprovalRule::ThreeFlag,
            scope: scope(ScopeKind::Web, "pages"),
            preview: items([("Address", green)]),
            remember: Remember::Once,
        },
        Decision::Allow,
        None,
    );
    finished(&mut r, &mut s, "cal_0006", page, read_meta(green));
    close(&mut r, &mut s, "It still says 80 degrees for two minutes.");

    // Turn 5: a search asks the same way; this one is denied.
    open(&mut r, &mut s, "Find me a teapot.", None, true);
    asked(
        &mut r,
        &mut s,
        Ask {
            id: "cal_0007",
            tool: "web_search",
            input: object([("query", "teapots for green tea")]),
            rule: ApprovalRule::ThreeFlag,
            scope: scope(ScopeKind::Web, "search"),
            preview: items([("Search for", "teapots for green tea")]),
            remember: Remember::Once,
        },
        Decision::Deny,
        None,
    );
    close(&mut r, &mut s, "Understood, I did not search.");
    r.finish()
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! "Allow for this session" covers what the person saw: the same tool,
//! acting the same way on the same folder or site, in that session. Another
//! tool on the same place, or the same tool on another place, asks again;
//! revoking the grant ends the answer.

use harness_core::access::{Access, Scope};
use harness_core::future::BoxFuture;
use harness_core::offer::KitMember;
use harness_core::*;
use harness_host::*;
use harness_toolkit::Standing;
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

/// A kit tool on the place its input names.
struct PlaceTool {
    name: &'static str,
    kit: &'static str,
    effect: Effect,
    kind: ScopeKind,
}

fn place(kind: &ScopeKind, id: &str) -> Scope {
    Scope {
        kind: kind.clone(),
        id: id.into(),
        label: id.into(),
    }
}

impl Tool for PlaceTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.into(),
            description: "Act on a place.".into(),
            input_schema: Value::object([("type", Value::from("object"))]),
            kind: ToolKind::Engine,
            effects: vec![self.effect.clone()],
            concurrency: Concurrency::Serial,
            scope: Some(self.kind.clone()),
        }
    }

    fn call<'a>(&'a self, _input: &'a Value, _cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async { ToolOutput::Done(ToolDone::ok("done")) })
    }

    fn kit(&self) -> Option<KitMember> {
        Some(KitMember {
            kit: self.kit,
            core: false,
        })
    }

    fn access<'a>(
        &'a self,
        input: &'a Value,
        _cx: &'a ToolCtx,
    ) -> Option<BoxFuture<'a, Result<Access, ToolDone>>> {
        let id = input
            .get("at")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let kind = self.kind.clone();
        Some(Box::pin(async move {
            Ok(Access {
                sensitive: false,
                scope: place(&kind, &id),
                preview: Vec::new(),
                reversible: true,
                remember: Remember::Session,
                confined: false,
                effects: None,
                also: Vec::new(),
                adds: Vec::new(),
            })
        }))
    }
}

fn host() -> MemoryHost {
    let mut cfg = memory_config();
    let tools = [
        (
            "write_file",
            "files",
            Effect::ModifiesData,
            ScopeKind::Folder,
        ),
        (
            "move_file",
            "files",
            Effect::ModifiesData,
            ScopeKind::Folder,
        ),
        ("page_act", "files", Effect::ActsOutward, ScopeKind::Site),
        ("post_form", "files", Effect::ActsOutward, ScopeKind::Site),
    ];
    for (name, kit, effect, kind) in tools {
        cfg.tools.retain(|t| t.spec().name != name);
        cfg.tools.push(Arc::new(PlaceTool {
            name,
            kit,
            effect,
            kind,
        }));
    }
    MemoryHost::with(cfg)
}

fn issue(m: &MemoryHost, effect: Effect, scope: Scope) {
    m.grants.issue(Standing {
        app: AppId::from("chat"),
        effect,
        scope,
        ask_first: true,
    });
}

/// Send one turn that calls `tool` at `at`, and say whether it asked.
fn asks(m: &MemoryHost, a: &Caller, s: &SessionId, tool: &str, at: &str) -> bool {
    let before = pending(m, s).len();
    m.model.calls(&[(tool, &format!("{{\"at\":\"{at}\"}}"))]);
    m.model.text("Done.");
    let input = Input {
        content: vec![Block::text("Go.")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    m.block_on(m.host.send(a, s, input)).unwrap();
    pending(m, s).len() > before
}

fn pending(m: &MemoryHost, s: &SessionId) -> Vec<ApprovalId> {
    let shell = m.caller(&m.shell_token());
    let all = m.block_on(m.host.list_approvals(&shell)).unwrap();
    all.into_iter()
        .filter(|p| &p.session == s)
        .map(|p| p.request.approval)
        .collect()
}

/// Answer the session's open approval: allowed for the session.
fn allow_for_session(m: &MemoryHost, s: &SessionId) {
    let shell = m.caller(&m.shell_token());
    let id = pending(m, s).pop().expect("an open approval");
    let t = m.user_action(&shell, s, &id);
    let how = Some(Remember::Session);
    m.block_on(
        m.host
            .decide_approval(&shell, s, &id, DecisionInput::Allow, how, Some(t)),
    )
    .unwrap();
}

/// Deny every open approval of the session, so the next turn can start.
fn deny_open(m: &MemoryHost, s: &SessionId) {
    let shell = m.caller(&m.shell_token());
    for id in pending(m, s) {
        let t = m.user_action(&shell, s, &id);
        m.block_on(
            m.host
                .decide_approval(&shell, s, &id, DecisionInput::Deny, None, Some(t)),
        )
        .unwrap();
    }
}

#[test]
fn a_session_answer_covers_the_same_tool_on_the_same_folder_only() {
    let m = host();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    issue(
        &m,
        Effect::ModifiesData,
        place(&ScopeKind::Folder, "design"),
    );
    issue(&m, Effect::ModifiesData, place(&ScopeKind::Folder, "notes"));
    let s = m
        .block_on(
            m.host
                .create_session(&a, &PresetId::from("test"), CreateOptions::default()),
        )
        .unwrap();
    assert!(asks(&m, &a, &s, "write_file", "design"));
    allow_for_session(&m, &s);
    // The same tool on the same folder runs without asking.
    assert!(!asks(&m, &a, &s, "write_file", "design"));
    // Another tool with the same act on the same folder asks again.
    assert!(asks(&m, &a, &s, "move_file", "design"));
    deny_open(&m, &s);
    // The same tool on another folder asks again.
    assert!(asks(&m, &a, &s, "write_file", "notes"));
    deny_open(&m, &s);
    // Revoked, the grant ends the answer: the call is refused, not run.
    m.grants
        .revoke(&AppId::from("chat"), &place(&ScopeKind::Folder, "design"));
    assert!(!asks(&m, &a, &s, "write_file", "design"));
    let last = m.log(&s).into_iter().rev().find_map(|e| match e.event {
        Event::ToolResult(r) => Some(r.outcome),
        _ => None,
    });
    assert_eq!(last, Some(ToolOutcome::Denied));
    // Issued again, it asks again.
    issue(
        &m,
        Effect::ModifiesData,
        place(&ScopeKind::Folder, "design"),
    );
    assert!(asks(&m, &a, &s, "write_file", "design"));
    // An answer from before the revoke is gone for good: allowing another
    // tool there now does not bring it back for this one.
    deny_open(&m, &s);
    assert!(asks(&m, &a, &s, "move_file", "design"));
    allow_for_session(&m, &s);
    assert!(!asks(&m, &a, &s, "move_file", "design"));
    assert!(asks(&m, &a, &s, "write_file", "design"));
    deny_open(&m, &s);
    // An answer given while the grant was revoked is not kept: once the
    // grant is issued again, the tool asks again.
    assert!(asks(&m, &a, &s, "write_file", "design"));
    m.grants
        .revoke(&AppId::from("chat"), &place(&ScopeKind::Folder, "design"));
    allow_for_session(&m, &s);
    issue(
        &m,
        Effect::ModifiesData,
        place(&ScopeKind::Folder, "design"),
    );
    assert!(asks(&m, &a, &s, "write_file", "design"));
    deny_open(&m, &s);
    // A purge takes the session's answers with it.
    let shell = m.caller(&m.shell_token());
    m.block_on(m.host.purge(&shell, &AppId::from("chat")))
        .unwrap();
    let s2 = m
        .block_on(
            m.host
                .create_session(&a, &PresetId::from("test"), CreateOptions::default()),
        )
        .unwrap();
    assert!(asks(&m, &a, &s2, "move_file", "design"));
}

#[test]
fn a_session_answer_on_a_site_covers_the_same_tool_only() {
    let m = host();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    issue(&m, Effect::ActsOutward, place(&ScopeKind::Site, "*"));
    let s = m
        .block_on(
            m.host
                .create_session(&a, &PresetId::from("test"), CreateOptions::default()),
        )
        .unwrap();
    assert!(asks(&m, &a, &s, "page_act", "example.org"));
    allow_for_session(&m, &s);
    assert!(!asks(&m, &a, &s, "page_act", "example.org"));
    // Another tool acting on the same site asks again, and so does the
    // same tool on another site.
    assert!(asks(&m, &a, &s, "post_form", "example.org"));
    deny_open(&m, &s);
    assert!(asks(&m, &a, &s, "page_act", "example.net"));
    deny_open(&m, &s);
    // Another session asks again.
    let s2 = m
        .block_on(
            m.host
                .create_session(&a, &PresetId::from("test"), CreateOptions::default()),
        )
        .unwrap();
    assert!(asks(&m, &a, &s2, "page_act", "example.org"));
}

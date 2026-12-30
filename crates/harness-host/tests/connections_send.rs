// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sending through a connection: an approved send whose outcome the log
//! does not hold is never sent again, and an approval of one operation
//! does not cover another.

use harness_core::*;
use harness_host::*;
use harness_log::store::MemoryStore;
use harness_toolkit::connectors::ScriptedConnections;
use harness_toolkit::services::{Connection, Operation};
use std::sync::Arc;

const PRESET: &str = "id = \"chatops\"\nversion = 1\nclass = \"interactive\"\n\
    [persona]\nprompt = \"You help with a team chat.\"\n[model]\nid = \"test:scripted\"\n\
    [kits]\nuse = [\"connectors\"]\n\
    [limits]\ntokens = 100000\nsteps = 16\nwall_ms = 600000\n";

fn acting(name: &str) -> Operation {
    Operation {
        name: name.into(),
        description: format!("{name} in the team chat"),
        input_schema: Value::object([("type", Value::from("object"))]),
        reads_only: false,
    }
}

fn service() -> Arc<ScriptedConnections> {
    let svc = ScriptedConnections::new();
    let ops = ["send_message", "ban_member"];
    svc.add(
        "chat",
        Connection::new("chat", "Team chat", &ops),
        ops.iter().map(|o| acting(o)).collect(),
    );
    svc
}

fn host(
    svc: &Arc<ScriptedConnections>,
    restart: Option<(Arc<MemoryStore>, Arc<MemoryPresets>)>,
) -> MemoryHost {
    let mut cfg = memory_config();
    cfg.ceiling.autonomy = harness_policy::Autonomy::Trusted;
    let mut b = MemoryHost::builder().config(cfg);
    if let Some((store, presets)) = restart {
        b = b.restarted(store, presets);
    }
    b.connections(svc.clone()).build()
}

fn act(operation: &str) -> (String, String) {
    let input = format!(r#"{{"connection":"chat","operation":"{operation}","input":"{{}}"}}"#);
    ("connection_act".into(), input)
}

struct Rig {
    m: MemoryHost,
    app: Caller,
    s: SessionId,
}

fn rig(svc: &Arc<ScriptedConnections>) -> Rig {
    let m = host(svc, None);
    let app = m.caller(&m.app_token("chat", AppKind::FirstParty));
    m.block_on(m.host.put_preset(&app, PRESET.to_owned()))
        .unwrap();
    let made = m
        .host
        .create_session(&app, &PresetId::from("chatops"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    Rig { m, app, s }
}

impl Rig {
    fn turn(&self, calls: &[(String, String)]) {
        let calls: Vec<(&str, &str)> = calls
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        self.m.model.calls(&calls);
        self.m.model.text("Done.");
        let input = Input {
            content: vec![Block::text("Go on.")],
            client_ref: None,
            user_action: None,
            screen: false,
        };
        self.m
            .block_on(self.m.host.send(&self.app, &self.s, input))
            .unwrap();
    }

    fn requests(&self) -> Vec<ApprovalRequest> {
        let log = self.m.log(&self.s).into_iter();
        log.filter_map(|e| match e.event {
            Event::ApprovalRequest(a) => Some(a),
            _ => None,
        })
        .collect()
    }

    /// Allow the newest request, remembered as `remember` says.
    fn allow(&self, remember: Option<Remember>) {
        let shell = self.m.caller(&self.m.shell_token());
        let id = self.requests().last().expect("a request").approval.clone();
        let t = self.m.user_action(&shell, &self.s, &id);
        let d = self.m.host.decide_approval(
            &shell,
            &self.s,
            &id,
            DecisionInput::Allow,
            remember,
            Some(t),
        );
        self.m.block_on(d).unwrap();
    }
}

// T-KIT-22-3
#[test]
fn unknown_outcome_is_not_resent() {
    let svc = service();
    svc.hang("chat", "send_message");
    let r = rig(&svc);
    r.turn(&[act("send_message")]);
    r.allow(None);
    assert_eq!(svc.calls().len(), 1, "the send started");
    let (store, presets) = (r.m.store.clone(), r.m.presets.clone());
    let s = r.s.clone();
    drop(r);
    let m = host(&svc, Some((store, presets)));
    assert_eq!(m.block_on(m.host.recover()), Ok(1));
    m.spawner.run();
    let results: Vec<ToolResult> = (m.log(&s).into_iter())
        .filter_map(|e| match e.event {
            Event::ToolResult(t) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(results.len(), 1);
    assert_eq!(
        results[0].content,
        vec![Block::text(runtime::OUTCOME_UNKNOWN)]
    );
    assert_eq!(svc.calls().len(), 1, "nothing was sent again");
}

// T-KIT-29-1
#[test]
fn moderation_through_a_connection_always_asks() {
    let svc = service();
    let r = rig(&svc);
    r.turn(&[act("send_message")]);
    let first = r.requests();
    assert_eq!(first.len(), 1);
    r.allow(Some(Remember::Once));
    r.turn(&[act("ban_member")]);
    assert_eq!(r.requests().len(), 2, "a different operation asks again");
    assert_eq!(svc.calls().len(), 1);
}

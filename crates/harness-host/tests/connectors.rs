// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The connectors kit in the host: the three tools appear at a turn
//! boundary once something is connected, and a listing sets both session
//! flags, so the next outward call asks under the three-flag rule.

use harness_core::future::BoxFuture;
use harness_core::*;
use harness_host::*;
use harness_toolkit::connectors::ScriptedConnections;
use harness_toolkit::services::{Connection, Operation};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

const PRESET: &str = "id = \"mail\"\nversion = 1\nclass = \"interactive\"\n\
    [persona]\nprompt = \"You help with mail.\"\n[model]\nid = \"test:scripted\"\n\
    [kits]\nuse = [\"connectors\"]\n\
    [limits]\ntokens = 100000\nsteps = 16\nwall_ms = 600000\n";

const NAMES: [&str; 3] = ["connections", "connection_read", "connection_act"];

fn send() -> Operation {
    Operation {
        name: "send".into(),
        description: "Send a message".into(),
        input_schema: Value::object([("type", Value::from("object"))]),
        reads_only: false,
    }
}

fn mail(svc: &ScriptedConnections) {
    svc.add(
        "chat",
        Connection::new("mail-1", "Work mail", &["send"]),
        vec![send()],
    );
}

struct Rig {
    m: MemoryHost,
    app: Caller,
    s: SessionId,
}

fn rig(svc: &Arc<ScriptedConnections>) -> Rig {
    rig_with(svc, PRESET)
}

fn rig_with(svc: &Arc<ScriptedConnections>, preset: &str) -> Rig {
    rig_on(svc, preset, Profile::Standard)
}

fn rig_on(svc: &Arc<ScriptedConnections>, preset: &str, profile: Profile) -> Rig {
    let mut cfg = memory_config();
    cfg.ceiling.autonomy = harness_policy::Autonomy::Trusted;
    let m = MemoryHost::builder()
        .config(cfg)
        .profile(Some(profile))
        .tools(vec![
            Arc::new(Flag("peek")),
            Arc::new(Flag("fetch")),
            Arc::new(Flag("look_a")),
            Arc::new(Flag("look_b")),
            Arc::new(Flag("look_c")),
            Arc::new(Flag("look_d")),
        ])
        .connections(svc.clone())
        .build();
    let app = m.caller(&m.app_token("chat", AppKind::FirstParty));
    m.block_on(m.host.put_preset(&app, preset.to_owned()))
        .unwrap();
    let made = m
        .host
        .create_session(&app, &PresetId::from("mail"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    Rig { m, app, s }
}

impl Rig {
    fn turn(&self, says: &str, calls: &[(&str, &str)]) {
        self.m.model.calls(calls);
        self.m.model.text("Done.");
        let input = Input {
            content: vec![Block::text(says)],
            client_ref: None,
            user_action: None,
            screen: false,
        };
        self.m
            .block_on(self.m.host.send(&self.app, &self.s, input))
            .unwrap();
    }

    /// The rules asked under so far.
    fn asked(&self) -> Vec<ApprovalRule> {
        let log = self.m.log(&self.s).into_iter();
        log.filter_map(|e| match e.event {
            Event::ApprovalRequest(a) => Some(a.rule),
            _ => None,
        })
        .collect()
    }

    /// Allow every approval still open, and those that follow.
    fn allow_open(&self) {
        while self.allow_once() {}
    }

    /// Allow the approvals open now; whether there were any.
    fn allow_once(&self) -> bool {
        let mut any = false;
        let shell = self.m.caller(&self.m.shell_token());
        let log = self.m.log(&self.s);
        let decided: Vec<ApprovalId> = log
            .iter()
            .filter_map(|e| match &e.event {
                Event::ApprovalDecision(d) => Some(d.approval.clone()),
                _ => None,
            })
            .collect();
        for e in &log {
            if let Event::ApprovalRequest(a) = &e.event {
                if !decided.contains(&a.approval) {
                    let t = self.m.user_action(&shell, &self.s, &a.approval);
                    let how = DecisionInput::Allow;
                    let d = self.m.host.decide_approval(
                        &shell,
                        &self.s,
                        &a.approval,
                        how,
                        None,
                        Some(t),
                    );
                    self.m.block_on(d).unwrap();
                    any = true;
                }
            }
        }
        any
    }

    /// The tool names of each turn's first step that lists them.
    fn offered(&self) -> Vec<Vec<String>> {
        let log = self.m.log(&self.s);
        log.iter()
            .filter_map(|e| match &e.event {
                Event::StepStart(st) => Some(
                    st.tools
                        .as_ref()
                        .map(|t| t.iter().map(|t| t.name.clone()).collect::<Vec<_>>()),
                ),
                _ => None,
            })
            .flatten()
            .collect()
    }
}

// T-TLS-26-3
#[test]
fn connection_tools_appear_at_the_next_turn() {
    let svc = ScriptedConnections::new();
    let r = rig(&svc);
    r.turn("Hello.", &[]);
    let first = r.offered();
    assert!(
        first.iter().flatten().all(|n| !NAMES.contains(&n.as_str())),
        "{first:?}"
    );
    mail(&svc);
    r.turn("Now my mail.", &[]);
    let last = r.offered().pop().expect("turn 2 lists its tools");
    for n in NAMES {
        assert!(last.iter().any(|t| t == n), "{n} in {last:?}");
    }
}

// T-TLS-21-3
#[test]
fn listing_sets_private_and_untrusted_flags() {
    let svc = ScriptedConnections::new();
    mail(&svc);
    let r = rig(&svc);
    let act = "{\"connection\":\"mail-1\",\"operation\":\"send\",\"input\":\"{}\"}";
    r.turn("Send it.", &[("connections", "{}")]);
    r.turn("Send it now.", &[("connection_act", act)]);
    let asked: Vec<ApprovalRule> =
        r.m.log(&r.s)
            .into_iter()
            .filter_map(|e| match e.event {
                Event::ApprovalRequest(a) => Some(a.rule),
                _ => None,
            })
            .collect();
    assert_eq!(asked, vec![ApprovalRule::ThreeFlag]);
}

/// An engine tool that only sets one session flag.
struct Flag(&'static str);

impl Tool for Flag {
    fn spec(&self) -> ToolSpec {
        let effect = match self.0 {
            "peek" => Effect::ReadsPrivateData,
            _ => Effect::IngestsUntrustedContent,
        };
        ToolSpec {
            name: self.0.into(),
            description: "Look at something.".into(),
            input_schema: Value::object([("type", Value::from("object"))]),
            kind: ToolKind::Engine,
            effects: vec![effect],
            concurrency: Concurrency::Serial,
            scope: None,
        }
    }
    fn call<'a>(&'a self, _: &'a Value, _: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async { ToolOutput::Done(ToolDone::ok("seen")) })
    }
    fn kit(&self) -> Option<harness_core::offer::KitMember> {
        self.0
            .starts_with("look_")
            .then_some(harness_core::offer::KitMember {
                kit: "files",
                core: true,
            })
    }
}

// T-TLS-23-2
#[test]
fn unverified_connection_always_asks() {
    let act = "{\"connection\":\"notes-x\",\"operation\":\"list_notes\"}";
    for autonomy in ["strict", "supervised", "trusted"] {
        for (private, untrusted) in [(false, false), (true, false), (false, true), (true, true)] {
            let svc = ScriptedConnections::new();
            let mut conn = Connection::new("notes-x", "Notes", &["list_notes"]);
            conn.verified = false;
            let list = Operation {
                reads_only: true,
                name: "list_notes".into(),
                ..send()
            };
            svc.add("chat", conn, vec![list]);
            let preset = PRESET
                .replace("[kits]", "[tools]\nallow = [\"peek\", \"fetch\"]\n[kits]")
                .replace(
                    "wall_ms = 600000\n",
                    "wall_ms = 600000\n[policy]\nautonomy = \"AUT\"\n",
                )
                .replace("AUT", autonomy);
            let r = rig_with(&svc, &preset);
            let mut first: Vec<(&str, &str)> = Vec::new();
            first.extend(private.then_some(("peek", "{}")));
            first.extend(untrusted.then_some(("fetch", "{}")));
            r.turn("Look.", &first);
            r.allow_open();
            let before = r.asked().len();
            r.turn("List my notes.", &[("connection_act", act)]);
            let rules = r.asked();
            let state = format!("{autonomy} {private} {untrusted}");
            assert_eq!(rules.len(), before + 1, "{state}");
            let rule = rules.last().unwrap();
            if private && untrusted {
                assert_eq!(rule, &ApprovalRule::ThreeFlag, "{state}");
            }
        }
    }
}

/// The built-in chat preset names the three tools in `tools.allow`, and
/// still gets them from the kit.
#[test]
fn the_chat_preset_is_offered_the_connection_tools() {
    let svc = ScriptedConnections::new();
    mail(&svc);
    let m = MemoryHost::builder()
        .profile(Some(Profile::Standard))
        .connections(svc.clone())
        .build();
    let app = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let made = m
        .host
        .create_session(&app, &PresetId::from("chat"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    let r = Rig { m, app, s };
    r.turn("Hello.", &[]);
    let first = r.offered().remove(0);
    for n in NAMES {
        assert!(first.iter().any(|t| t == n), "{n} in {first:?}");
    }
}

/// Under the trusted preset, a reviewed connector's call runs without
/// asking, judged on the turn's own view of the connections, and each
/// turn fetches the connections once for its gate, listing and calls.
#[test]
fn verified_connection_runs_without_asking_and_lists_once() {
    let svc = ScriptedConnections::new();
    mail(&svc);
    let trusted = "wall_ms = 600000\n[policy]\nautonomy = \"trusted\"\n";
    let r = rig_with(&svc, &PRESET.replace("wall_ms = 600000\n", trusted));
    let act = "{\"connection\":\"mail-1\",\"operation\":\"send\",\"input\":\"{}\"}";
    let before = svc.lists();
    r.turn("Send it.", &[("connection_act", act)]);
    assert_eq!(r.asked(), Vec::<ApprovalRule>::new());
    assert_eq!(svc.calls().len(), 1, "the call was sent");
    assert_eq!(
        svc.lists() - before,
        1,
        "one fetch for the gate and the call"
    );
    r.turn("What is connected?", &[("connections", "{}")]);
    assert_eq!(svc.lists() - before, 2, "one fetch a turn");
}

/// The trusted preset, over `kits`.
fn trusted(kits: &str) -> String {
    let policy = "wall_ms = 600000\n[policy]\nautonomy = \"trusted\"\n";
    PRESET
        .replace("wall_ms = 600000\n", policy)
        .replace("use = [\"connectors\"]", kits)
}

const SEND: &str = "{\"connection\":\"mail-1\",\"operation\":\"send\",\"input\":\"{}\"}";

/// A call forwarded by `find_tool` meets the gate as the call it forwards:
/// on a connection that is not reviewed it asks, and nothing is sent.
#[test]
fn a_found_connection_act_on_an_unreviewed_connection_asks() {
    let svc = ScriptedConnections::new();
    mail(&svc);
    svc.set_verified("mail-1", false);
    let r = rig_on(
        &svc,
        &trusted("use = [\"files\", \"connectors\"]"),
        Profile::Intel,
    );
    let found = format!("{{\"use\":\"connection_act\",\"input\":{SEND}}}");
    r.turn("Send it.", &[("find_tool", &found)]);
    let first = r.offered().remove(0);
    assert!(!first.iter().any(|t| t == "connection_act"), "{first:?}");
    assert_eq!(r.asked().len(), 1);
    assert_eq!(svc.lists(), 1, "the gate's view was taken");
    assert!(svc.calls().is_empty(), "nothing ran unasked");
}

/// When the fetch of the turn's view fails or runs past its deadline,
/// the gate asks, even for a reviewed connector, and nothing runs unasked.
#[test]
fn a_failed_or_late_fetch_leaves_the_gate_asking() {
    for hang in [false, true] {
        let svc = ScriptedConnections::new();
        mail(&svc);
        let r = rig_with(&svc, &trusted("use = [\"connectors\"]"));
        match hang {
            true => svc.plan.hang("list"),
            false => svc.plan.fail_n("list", 1),
        }
        r.turn("Send it.", &[("connection_act", SEND)]);
        if hang {
            assert!(r.asked().is_empty(), "the call waits for the view");
            r.m.advance(harness_tools::deadline::CONNECTION_MS);
        }
        assert_eq!(r.asked().len(), 1, "hang {hang}");
        assert!(svc.calls().is_empty(), "hang {hang}");
    }
}

/// A turn whose reply calls no connector fetches no connections, even
/// when the session may call them.
#[test]
fn a_turn_without_connector_calls_fetches_nothing() {
    let svc = ScriptedConnections::new();
    mail(&svc);
    let preset =
        trusted("use = [\"connectors\"]").replace("[kits]", "[tools]\nallow = [\"peek\"]\n[kits]");
    let r = rig_with(&svc, &preset);
    r.turn("Hello.", &[]);
    r.turn("Look.", &[("peek", "{}")]);
    let last = r.offered().pop().unwrap();
    assert!(last.iter().any(|t| t == "connection_act"), "{last:?}");
    assert_eq!((svc.lists(), svc.operation_fetches()), (0, 0));
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The addresses a person wrote, through the host: a fork made before
//! the turn that wrote one, an address that comes from a page, and one
//! that is only a mention's label.

use harness_core::*;
use harness_host::*;
use harness_toolkit::browser::ScriptedSurface;
use harness_toolkit::web::{web_grants, FakeEgress};
use std::sync::Arc;

const MEMBERS: &str = "https://example.org/members";

struct Rig {
    m: MemoryHost,
    app: Caller,
}

fn preset() -> String {
    "id = \"web-qa\"\nversion = 1\nname = \"Web\"\nclass = \"interactive\"\n\
     [persona]\nprompt = \"You are a test assistant.\"\n\
     [model]\nid = \"test:scripted\"\nmax_output_tokens = 256\n\
     [kits]\nuse = [\"web\", \"browser\"]\n\
     [limits]\ntokens = 20000\nsteps = 8\nwall_ms = 60000\n\
     [policy]\nautonomy = \"trusted\"\n"
        .to_owned()
}

fn rig() -> Rig {
    let web = Arc::new(FakeEgress::new());
    web.serve(MEMBERS, "Members", "For members.\n");
    web.disallow(MEMBERS);
    web.serve(
        "https://example.org/tea",
        "Tea",
        &format!("Tea is a drink. Members read {MEMBERS} for more.\n"),
    );
    let surface = Arc::new(ScriptedSurface::new());
    surface.serve(
        "https://example.org/tea",
        harness_toolkit::browser::Doc::new("Tea").text(&format!("Members: {MEMBERS}")),
    );
    let deps = WebDeps {
        egress: Some(web),
        search: None,
        surface: Some(surface),
        deny: Vec::new(),
    };
    let mut cfg = memory_config();
    cfg.ceiling.autonomy = harness_policy::Autonomy::Trusted;
    let m = MemoryHost::with_web(cfg, None, None, deps);
    for grant in web_grants("chat") {
        m.grants.issue(grant);
    }
    let app = m.caller(&m.app_token("chat", AppKind::FirstParty));
    m.block_on(m.host.put_preset(&app, preset())).unwrap();
    Rig { m, app }
}

impl Rig {
    fn create(&self) -> SessionId {
        let made = self.m.host.create_session(
            &self.app,
            &PresetId::from("web-qa"),
            CreateOptions::default(),
        );
        self.m.block_on(made).unwrap()
    }

    fn send(&self, s: &SessionId, content: Vec<Block>, calls: &[(&str, &str)]) {
        self.m.model.calls(calls);
        let input = Input {
            content,
            client_ref: None,
            user_action: None,
            screen: false,
        };
        self.m
            .block_on(self.m.host.send(&self.app, s, input))
            .unwrap();
    }

    fn turn(&self, s: &SessionId, says: &str, calls: &[(&str, &str)]) {
        self.send(s, vec![Block::text(says)], calls);
    }

    /// The code of the session's newest tool result.
    fn last_code(&self, s: &SessionId) -> Option<String> {
        let log = self.m.log(s);
        let r = log.iter().rev().find_map(|e| match &e.event {
            Event::ToolResult(r) => Some(r.clone()),
            _ => None,
        });
        r.expect("a result").error.map(|e| e.code)
    }

    /// The turns of a session, in order.
    fn turns(&self, s: &SessionId) -> Vec<TurnId> {
        let mut out: Vec<TurnId> = Vec::new();
        for e in self.m.log(s) {
            if let (Event::TurnStart(_), Some(t)) = (&e.event, &e.turn) {
                out.push(t.clone());
            }
        }
        out
    }
}

fn members_call() -> (&'static str, String) {
    ("read_url", format!("{{\"url\":\"{MEMBERS}\"}}"))
}

#[test]
fn a_fork_made_before_the_turn_that_wrote_an_address_does_not_have_it() {
    let r = rig();
    let s = r.create();
    r.turn(&s, "Hello.", &[]);
    let (name, input) = members_call();
    r.turn(&s, &format!("Read {MEMBERS} please."), &[(name, &input)]);
    assert_eq!(r.last_code(&s), None, "the person wrote it");
    let turns = r.turns(&s);
    assert_eq!(turns.len(), 2);

    let before = r.m.host.fork_session(
        &r.app,
        &s,
        ForkPoint::BeforeTurn(turns[1].clone()),
        ForkReason::Branch,
    );
    let fork = r.m.block_on(before).unwrap();
    r.turn(&fork, "Read it again.", &[(name, &input)]);
    assert_eq!(r.last_code(&fork).as_deref(), Some("web.disallowed"));

    let after = r.m.host.fork_session(
        &r.app,
        &s,
        ForkPoint::AfterTurn(turns[1].clone()),
        ForkReason::Branch,
    );
    let fork = r.m.block_on(after).unwrap();
    r.turn(&fork, "Read it again.", &[(name, &input)]);
    assert_eq!(r.last_code(&fork), None);
}

#[test]
fn an_address_from_a_page_or_a_search_is_the_models_choice() {
    let r = rig();
    let s = r.create();
    let (name, input) = members_call();
    r.turn(
        &s,
        "Read the tea page.",
        &[("read_url", "{\"url\":\"https://example.org/tea\"}")],
    );
    assert_eq!(r.last_code(&s), None);
    r.turn(&s, "Go on.", &[(name, &input)]);
    assert_eq!(r.last_code(&s).as_deref(), Some("web.disallowed"));
    r.turn(
        &s,
        "Open the tea page.",
        &[("page_open", "{\"url\":\"https://example.org/tea\"}")],
    );
    assert_eq!(r.last_code(&s), None);
    r.turn(&s, "Go on.", &[(name, &input)]);
    assert_eq!(r.last_code(&s).as_deref(), Some("web.disallowed"));
}

#[test]
fn an_address_that_is_only_a_mentions_label_is_not_written_by_the_person() {
    let r = rig();
    let s = r.create();
    let (name, input) = members_call();
    let mention = Block::Mention {
        target: "link".into(),
        id: "m1".into(),
        label: MEMBERS.into(),
    };
    r.send(
        &s,
        vec![mention, Block::text("Read that.")],
        &[(name, &input)],
    );
    assert_eq!(r.last_code(&s).as_deref(), Some("web.disallowed"));
    // Written as text, in the same session, it is theirs.
    r.turn(&s, &format!("Read {MEMBERS}"), &[(name, &input)]);
    assert_eq!(r.last_code(&s), None);
}

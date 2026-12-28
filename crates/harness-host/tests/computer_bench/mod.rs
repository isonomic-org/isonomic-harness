// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A memory host with the computer kit over a scripted desktop: Notes in
//! front with its `Shopping` window and Mail behind, both switches on for
//! `chat`, and helpers to run a call and answer its card.

#![allow(dead_code)]

use harness_core::*;
use harness_host::*;
use harness_senses::screen::fake::{ScriptedDesktop, Win};
use harness_senses::screen::{AppRef, ComputerKit, ComputerSettings};
use harness_toolkit::grants::switches::AppKindHint;
use harness_tools::MemoryResults;
use std::sync::Arc;

pub const NOTES: &str = "org.example.notes";
pub const MAIL: &str = "org.example.mail";

/// An interactive preset that names the computer kit, at `autonomy`.
pub fn preset(id: &str, class: &str, autonomy: &str) -> String {
    format!(
        "id = \"{id}\"\nversion = 1\nclass = \"{class}\"\n[persona]\nname = \"Helper\"\nprompt = \"Help.\"\n[model]\nid = \"test:scripted\"\n[tools]\nallow = [\"now\"]\n[kits]\nuse = [\"computer\"]\n[limits]\ntokens = 400000\nsteps = 48\nwall_ms = 600000\n[policy]\nautonomy = \"{autonomy}\"\n[post_turn]\ntitle = \"off\"\n"
    )
}

pub fn app(id: &str, name: &str) -> AppRef {
    AppRef {
        id: id.into(),
        name: name.into(),
    }
}

/// Notes in front with its `Shopping` window, and Mail behind.
pub fn scene() -> ScriptedDesktop {
    let shopping = [
        "window \"Shopping\"",
        "  button \"New\"",
        "  textbox \"Title\" = \"Milk\" (focused)",
        "  text \"2 items\"",
    ];
    ScriptedDesktop::new()
        .window(Win::new(app(NOTES, "Notes"), "Shopping", &shopping))
        .window(Win::new(
            app(MAIL, "Mail"),
            "Inbox",
            &["button \"Send\"", "row \"Hello\""],
        ))
}

pub struct Bench {
    pub m: MemoryHost,
    pub desk: Arc<ScriptedDesktop>,
    pub kit: Arc<ComputerKit>,
    pub a: Caller,
    pub shell: Caller,
}

/// The scene with default settings and both switches on.
pub fn bench() -> Bench {
    bench_with(scene(), ComputerSettings::default(), None)
}

/// A host over `desk`; `profile` overrides the memory config's.
pub fn bench_with(
    desk: ScriptedDesktop,
    settings: ComputerSettings,
    profile: Option<Profile>,
) -> Bench {
    built(desk, settings, profile, ScriptedModel::default())
}

/// The scene, with a model that reads images.
pub fn bench_vision() -> Bench {
    let model = ScriptedModel::default().with_vision();
    built(scene(), Default::default(), None, model)
}

fn built(
    desk: ScriptedDesktop,
    settings: ComputerSettings,
    profile: Option<Profile>,
    model: ScriptedModel,
) -> Bench {
    let desk = Arc::new(desk);
    let kit = ComputerKit::new(desk.clone(), Arc::new(MemoryResults::new()), settings);
    let mut builder = host(kit.clone(), model);
    if profile.is_some() {
        builder = builder.profile(profile);
    }
    let b = callers(builder.build(), desk, kit);
    for (id, class, autonomy) in [
        ("pc", "interactive", "supervised"),
        ("pc-strict", "interactive", "strict"),
        ("pc-trusted", "interactive", "trusted"),
    ] {
        let put = b.m.host.put_preset(&b.a, preset(id, class, autonomy));
        b.m.block_on(put).unwrap();
    }
    b.switch(Switch::Screen, true);
    b.switch(Switch::Control, true);
    b
}

/// A host with the kit and `model`, whose ceiling lets presets trust.
fn host(kit: Arc<ComputerKit>, model: ScriptedModel) -> MemoryHostBuilder {
    let mut cfg = memory_config();
    cfg.ceiling.autonomy = harness_policy::Autonomy::Trusted;
    MemoryHost::builder()
        .config(cfg)
        .model(Arc::new(model))
        .kit(kit)
}

fn callers(m: MemoryHost, desk: Arc<ScriptedDesktop>, kit: Arc<ComputerKit>) -> Bench {
    m.model.allow_empty_system();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let shell = m.caller(&m.shell_token());
    Bench {
        m,
        desk,
        kit,
        a,
        shell,
    }
}

impl Bench {
    /// The host started again over this one's stores, with a new kit over
    /// the same desktop and both switches on.
    pub fn restarted(&self) -> Bench {
        let results = Arc::new(MemoryResults::new());
        let kit = ComputerKit::new(self.desk.clone(), results, Default::default());
        let builder = host(kit.clone(), ScriptedModel::default())
            .restarted(self.m.store.clone(), self.m.presets.clone());
        let b = callers(builder.build(), self.desk.clone(), kit);
        b.switch(Switch::Screen, true);
        b.switch(Switch::Control, true);
        b.m.block_on(b.m.host.recover()).unwrap();
        b
    }
}

impl Bench {
    /// Turn a switch of `chat` on or off, as the person would.
    pub fn switch(&self, switch: Switch, on: bool) {
        let app = AppId::from("chat");
        let set = self
            .m
            .grants
            .set_switch(&app, &switch, on, AppKindHint::FirstParty);
        set.unwrap();
    }

    /// A new session of `chat` on preset `id`.
    pub fn create(&self, id: &str) -> SessionId {
        let made =
            self.m
                .host
                .create_session(&self.a, &PresetId::from(id), CreateOptions::default());
        self.m.block_on(made).unwrap()
    }

    /// The person says `text`.
    pub fn say_text(&self, s: &SessionId, text: &str) {
        let input = Input {
            content: vec![Block::text(text)],
            client_ref: None,
            user_action: None,
            screen: false,
        };
        self.m
            .block_on(self.m.host.send(&self.a, s, input))
            .unwrap();
    }

    /// The person says something.
    pub fn say(&self, s: &SessionId) {
        self.say_text(s, "Go on.");
    }

    /// The model makes `calls` in a new turn.
    pub fn calls(&self, s: &SessionId, calls: &[(&str, &str)]) {
        self.m.model.calls(calls);
        self.say(s);
    }

    /// The model calls `tool` with `input` in a new turn.
    pub fn call(&self, s: &SessionId, tool: &str, input: &str) {
        self.calls(s, &[(tool, input)]);
    }

    /// The cards asked so far.
    pub fn asked(&self, s: &SessionId) -> Vec<ApprovalRequest> {
        let log = self.m.log(s).into_iter();
        log.filter_map(|e| match e.event {
            Event::ApprovalRequest(r) => Some(r),
            _ => None,
        })
        .collect()
    }

    /// Answer the last card with `decision`, with a verified token.
    pub fn decide(&self, s: &SessionId, decision: DecisionInput) {
        let id = self.asked(s).pop().expect("a call asked").approval;
        let t = self.m.user_action(&self.shell, s, &id);
        let decided = self
            .m
            .host
            .decide_approval(&self.shell, s, &id, decision, None, Some(t));
        self.m.block_on(decided).unwrap();
    }

    /// Allow the last card once.
    pub fn allow(&self, s: &SessionId) {
        self.decide(s, DecisionInput::Allow);
    }

    /// The tool results, in order.
    pub fn results(&self, s: &SessionId) -> Vec<ToolResult> {
        let log = self.m.log(s).into_iter();
        log.filter_map(|e| match e.event {
            Event::ToolResult(r) => Some(r),
            _ => None,
        })
        .collect()
    }

    /// The text of the last tool result, or its error message.
    pub fn last(&self, s: &SessionId) -> String {
        let r = self.results(s).pop().expect("a result");
        match (r.content.first(), r.error) {
            (Some(Block::Text { text }), _) => text.clone(),
            (_, Some(e)) => format!("{}: {}", e.code, e.message),
            _ => String::new(),
        }
    }

    /// The error code of the last tool result.
    pub fn last_code(&self, s: &SessionId) -> Option<String> {
        self.results(s).pop()?.error.map(|e| e.code)
    }

    /// The tools the last reply step offered, by name.
    pub fn offered(&self, s: &SessionId) -> Vec<String> {
        let mut starts = self.m.log(s).into_iter().filter_map(|e| match e.event {
            Event::StepStart(ss) if ss.purpose == Purpose::Reply => ss.tools,
            _ => None,
        });
        let tools = starts.next_back().unwrap_or_default();
        tools.into_iter().map(|t| t.name).collect()
    }

    /// The computer tools the last reply step offered.
    pub fn computer(&self, s: &SessionId) -> Vec<String> {
        let names = harness_core::kits::SCREEN_NAMES;
        let offered = self.offered(s).into_iter();
        offered.filter(|n| names.contains(&n.as_str())).collect()
    }

    /// The log as one JSON text.
    pub fn log_text(&self, s: &SessionId) -> String {
        let log = self.m.log(s);
        log.iter()
            .map(|e| serde_json::to_string(e).unwrap())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// How many events of `kind` the log holds.
    pub fn count(&self, s: &SessionId, kind: &str) -> usize {
        let log = self.m.log(s);
        log.iter().filter(|e| e.event.type_name() == kind).count()
    }
}

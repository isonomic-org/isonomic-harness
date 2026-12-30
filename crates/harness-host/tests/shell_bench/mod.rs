// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A memory host with the shell kit over a scripted backend on the
//! person's machine, one folder linked for commands, and helpers to run
//! a command and answer its card.

#![allow(dead_code)]

use harness_core::access::Scope;
use harness_core::*;
use harness_host::*;
use harness_toolkit::shell::{ExecBackend, ScriptedExec, Step};
use harness_toolkit::Standing;
use std::sync::Arc;

/// An interactive preset that names the shell kit.
pub const PRESET: &str = "id = \"coder\"\nversion = 1\nclass = \"interactive\"\n[persona]\nname = \"Coder\"\n[model]\nid = \"test:scripted\"\n[tools]\nallow = [\"now\"]\n[kits]\nuse = [\"shell\"]\n[limits]\ntokens = 100000\nsteps = 16\nwall_ms = 600000\n[policy]\nautonomy = \"supervised\"\n[post_turn]\ntitle = \"off\"\n";

pub struct Bench {
    pub m: MemoryHost,
    pub exec: Arc<ScriptedExec>,
    pub a: Caller,
    pub b: Caller,
    pub shell: Caller,
}

/// Apps `chat` and `other`, Design linked to `chat` for commands.
pub fn bench() -> Bench {
    let exec = Arc::new(ScriptedExec::host());
    exec.on(
        "make serve",
        Step::Stay {
            first: "listening\n".into(),
            later: vec!["GET /\n".into()],
            exit: None,
        },
    );
    exec.on(
        "sudo -k ls",
        Step::Prompt {
            first: "Password: ".into(),
            replies: vec![("hunter2secret".into(), "ok\n".into())],
            exit: None,
        },
    );
    let backend = exec.clone() as Arc<dyn ExecBackend>;
    let m = MemoryHost::with_backends(memory_config(), None, None, Some(backend));
    linked(m, exec, true)
}

/// The host started again over `before`'s stores with a fresh backend:
/// nothing runs, and the same folder is linked.
pub fn restarted(before: &Bench, exec: Arc<ScriptedExec>) -> Bench {
    let backend = exec.clone() as Arc<dyn ExecBackend>;
    let m = MemoryHost::builder()
        .restarted(before.m.store.clone(), before.m.presets.clone())
        .exec(backend)
        .build();
    let b = linked(m, exec, false);
    b.m.block_on(b.m.host.recover()).unwrap();
    b
}

/// Design linked to `chat` for commands, the callers, and the preset
/// when it is not stored yet.
fn linked(m: MemoryHost, exec: Arc<ScriptedExec>, put: bool) -> Bench {
    m.model.allow_empty_system();
    let scope = Scope {
        kind: ScopeKind::Folder,
        id: "f1".into(),
        label: "Design".into(),
    };
    for (effect, ask_first) in [
        (Effect::ReadsPrivateData, false),
        (Effect::ModifiesData, true),
        (Effect::ExecutesCode, true),
    ] {
        m.grants.issue(Standing {
            app: AppId::from("chat"),
            effect,
            scope: scope.clone(),
            ask_first,
        });
    }
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let b = m.caller(&m.app_token("other", AppKind::FirstParty));
    let shell = m.caller(&m.shell_token());
    for c in [&a, &b].into_iter().filter(|_| put) {
        m.block_on(m.host.put_preset(c, PRESET.to_owned())).unwrap();
    }
    Bench {
        m,
        exec,
        a,
        b,
        shell,
    }
}

impl Bench {
    /// A new session of `caller`'s app.
    pub fn create(&self, caller: &Caller) -> SessionId {
        let made =
            self.m
                .host
                .create_session(caller, &PresetId::from("coder"), CreateOptions::default());
        self.m.block_on(made).unwrap()
    }

    /// The person says something.
    pub fn say(&self, s: &SessionId) {
        let input = Input {
            content: vec![Block::text("Go on.")],
            client_ref: None,
            user_action: None,
            screen: false,
        };
        self.m
            .block_on(self.m.host.send(&self.a, s, input))
            .unwrap();
    }

    /// The model calls `tool` with `input` in a new turn.
    pub fn calls(&self, s: &SessionId, tool: &str, input: &str) {
        self.m.model.calls(&[(tool, input)]);
        self.say(s);
    }

    /// The model runs `command` in Design (with `extra` JSON fields) and
    /// the person allows it once.
    pub fn run(&self, s: &SessionId, command: &str, extra: &str) {
        let input = format!("{{\"path\":\"Design\",\"command\":\"{command}\"{extra}}}");
        self.calls(s, "run_command", &input);
        self.allow(s);
    }

    /// Allow the last card once.
    pub fn allow(&self, s: &SessionId) {
        let id = self
            .m
            .log(s)
            .into_iter()
            .rev()
            .find_map(|e| match e.event {
                Event::ApprovalRequest(r) => Some(r.approval),
                _ => None,
            })
            .expect("a call asked");
        let t = self.m.user_action(&self.shell, s, &id);
        let decided =
            self.m
                .host
                .decide_approval(&self.shell, s, &id, DecisionInput::Allow, None, Some(t));
        self.m.block_on(decided).unwrap();
    }

    /// The text of every tool result, in order.
    pub fn results(&self, s: &SessionId) -> Vec<String> {
        let log = self.m.log(s).into_iter();
        log.filter_map(|e| match e.event {
            Event::ToolResult(r) => Some(match r.content.first() {
                Some(Block::Text { text }) => text.clone(),
                _ => r.error.map(|e| e.message).unwrap_or_default(),
            }),
            _ => None,
        })
        .collect()
    }

    /// The log as one JSON text.
    pub fn log_text(&self, s: &SessionId) -> String {
        let log = self.m.log(s);
        log.iter()
            .map(|e| serde_json::to_string(e).unwrap())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

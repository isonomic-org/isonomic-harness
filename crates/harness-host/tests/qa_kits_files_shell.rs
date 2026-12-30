// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The files and shell kits together through the host: what runs on a
//! grant, what asks, and what is refused before it touches anything.

use harness_core::access::Scope;
use harness_core::*;
use harness_host::*;
use harness_toolkit::files::MemoryFs;
use harness_toolkit::shell::{ExecBackend, ScriptedExec, Step};
use harness_toolkit::Standing;
use std::sync::Arc;

const PRESET: &str = "id = \"both\"\nversion = 1\nclass = \"interactive\"\n[persona]\nname = \"Both\"\n[model]\nid = \"test:scripted\"\n[tools]\nallow = [\"now\"]\n[kits]\nuse = [\"files\", \"shell\"]\n[limits]\ntokens = 100000\nsteps = 16\nwall_ms = 600000\n[policy]\nautonomy = \"supervised\"\n[post_turn]\ntitle = \"off\"\n";

fn folder(id: &str, label: &str) -> Scope {
    Scope {
        kind: ScopeKind::Folder,
        id: id.into(),
        label: label.into(),
    }
}

struct Bench {
    m: MemoryHost,
    fs: Arc<MemoryFs>,
    exec: Arc<ScriptedExec>,
    a: Caller,
    shell: Caller,
    s: SessionId,
}

/// Design (f1) and Notes (f2) are linked; `grants` say what the app holds.
fn bench(grants: &[(Effect, &str, bool)]) -> Bench {
    let fs = Arc::new(MemoryFs::new());
    fs.link("chat", "f1", "Design", false);
    fs.link("chat", "f2", "Notes", false);
    fs.put("f1", "notes.md", "one\ntwo\n");
    fs.put("f2", "todo.md", "milk\n");
    let exec = Arc::new(ScriptedExec::host());
    exec.on(
        "make",
        Step::Exit {
            code: 0,
            output: "built\n".into(),
        },
    );
    let backend = exec.clone() as Arc<dyn ExecBackend>;
    let m = MemoryHost::with_backends(memory_config(), Some(fs.clone()), None, Some(backend));
    // The preset sets no persona text, so its requests have no system text.
    m.model.allow_empty_system();
    for (effect, id, ask_first) in grants {
        let label = if *id == "f1" { "Design" } else { "Notes" };
        m.grants.issue(Standing {
            app: AppId::from("chat"),
            effect: effect.clone(),
            scope: folder(id, label),
            ask_first: *ask_first,
        });
    }
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let shell = m.caller(&m.shell_token());
    m.block_on(m.host.put_preset(&a, PRESET.to_owned()))
        .unwrap();
    let made = m
        .host
        .create_session(&a, &PresetId::from("both"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    Bench {
        m,
        fs,
        exec,
        a,
        shell,
        s,
    }
}

impl Bench {
    fn calls(&self, calls: &[(&str, &str)]) {
        self.m.model.calls(calls);
        let input = Input {
            content: vec![Block::text("Go on.")],
            client_ref: None,
            user_action: None,
            screen: false,
        };
        let sent = self.m.host.send(&self.a, &self.s, input);
        self.m.block_on(sent).unwrap();
    }

    fn requests(&self) -> Vec<ApprovalRequest> {
        let log = self.m.log(&self.s).into_iter();
        log.filter_map(|e| match e.event {
            Event::ApprovalRequest(r) => Some(r),
            _ => None,
        })
        .collect()
    }

    fn results(&self) -> Vec<ToolResult> {
        let log = self.m.log(&self.s).into_iter();
        log.filter_map(|e| match e.event {
            Event::ToolResult(r) => Some(r),
            _ => None,
        })
        .collect()
    }

    fn offered(&self) -> Vec<String> {
        let reqs = self.m.model.requests.lock().unwrap();
        let last = reqs.last().expect("the model was asked");
        last.tools.iter().map(|t| t.name.clone()).collect()
    }

    fn decide(&self, allow: bool) {
        let id = self.requests().pop().expect("a call asked").approval;
        let t = self.m.user_action(&self.shell, &self.s, &id);
        let how = if allow {
            DecisionInput::Allow
        } else {
            DecisionInput::Deny
        };
        let decided = self
            .m
            .host
            .decide_approval(&self.shell, &self.s, &id, how, None, Some(t));
        self.m.block_on(decided).unwrap();
    }
}

fn code(r: &ToolResult) -> Option<&str> {
    r.error.as_ref().map(|e| e.code.as_str())
}

fn text(r: &ToolResult) -> String {
    r.content
        .iter()
        .map(|b| match b {
            Block::Text { text } => text.clone(),
            _ => String::new(),
        })
        .collect()
}

#[test]
fn a_read_grant_never_lets_a_change_through() {
    let b = bench(&[(Effect::ReadsPrivateData, "f1", false)]);
    b.calls(&[
        ("read_file", "{\"path\":\"Design/notes.md\"}"),
        (
            "write_file",
            "{\"path\":\"Design/notes.md\",\"text\":\"x\"}",
        ),
        ("trash_path", "{\"path\":\"Design/notes.md\"}"),
        ("read_file", "{\"path\":\"Notes/todo.md\"}"),
    ]);
    let offered = b.offered();
    assert!(offered.contains(&"read_file".to_string()));
    for name in ["write_file", "edit_file", "trash_path", "run_command"] {
        assert!(!offered.contains(&name.to_string()), "{name} is offered");
    }
    let r = b.results();
    assert_eq!(r.len(), 4);
    // Only the read of Design runs; results may come in any order.
    let ok: Vec<String> = r
        .iter()
        .filter(|d| d.outcome == ToolOutcome::Ok)
        .map(text)
        .collect();
    assert_eq!(ok.len(), 1, "{ok:?}");
    assert!(ok[0].contains("one\ntwo"), "{ok:?}");
    assert!(b.requests().is_empty(), "nothing asks the person");
    assert_eq!(b.fs.get("f1", "notes.md").as_deref(), Some("one\ntwo\n"));
    assert!(b.fs.trashed().is_empty());
}

#[test]
fn a_change_marked_ask_first_shows_the_whole_change_and_a_denial_keeps_the_file() {
    let b = bench(&[
        (Effect::ReadsPrivateData, "f1", false),
        (Effect::ModifiesData, "f1", true),
    ]);
    let long = "line\\n".repeat(600);
    let input = format!("{{\"path\":\"Design/notes.md\",\"text\":\"{long}\"}}");
    // A whole rewrite needs the file read first.
    b.calls(&[("read_file", "{\"path\":\"Design/notes.md\"}")]);
    b.calls(&[("write_file", &input)]);
    let req = b.requests().pop().expect("the write asks");
    assert_eq!(req.rule, ApprovalRule::Grant);
    assert_eq!(req.scope, Some(folder("f1", "Design")));
    assert_eq!(req.reversible, Some(true));
    assert_eq!(req.preview[1].value, "line\n".repeat(600));
    b.decide(false);
    assert_eq!(b.results()[1].outcome, ToolOutcome::Denied);
    assert_eq!(b.fs.get("f1", "notes.md").as_deref(), Some("one\ntwo\n"));
}

#[test]
fn listing_the_linked_folders_needs_only_a_read_grant_on_one_of_them() {
    // The read grant is on the second linked folder only.
    let b = bench(&[(Effect::ReadsPrivateData, "f2", false)]);
    b.calls(&[("list_dir", "{\"path\":\"Notes\"}")]);
    b.calls(&[("read_file", "{\"path\":\"Design/notes.md\"}")]);
    let r = b.results();
    assert_eq!(r[0].outcome, ToolOutcome::Ok, "{}", text(&r[0]));
    assert_ne!(r[1].outcome, ToolOutcome::Ok, "Design has no grant");
}

#[test]
fn the_root_listing_is_covered_by_a_read_grant_on_any_linked_folder() {
    let b = bench(&[(Effect::ReadsPrivateData, "f2", false)]);
    b.calls(&[("list_dir", "{\"path\":\"\"}")]);
    let r = b.results();
    assert_eq!(r[0].outcome, ToolOutcome::Ok, "{}", text(&r[0]));
}

#[test]
fn files_and_a_command_in_one_session_run_or_ask_as_the_docs_say() {
    let b = bench(&[
        (Effect::ReadsPrivateData, "f1", false),
        (Effect::ModifiesData, "f1", false),
        (Effect::ExecutesCode, "f1", false),
    ]);
    b.calls(&[
        (
            "write_file",
            "{\"path\":\"Design/Makefile\",\"text\":\"all:\\n\"}",
        ),
        ("run_command", "{\"path\":\"Design\",\"command\":\"make\"}"),
    ]);
    // The write ran on its standing grant; the command waits for the person.
    assert_eq!(b.fs.get("f1", "Makefile").as_deref(), Some("all:\n"));
    let req = b.requests();
    assert_eq!(req.len(), 1);
    assert_eq!(req[0].rule, ApprovalRule::ExecutesCode);
    assert!(b.exec.ran().is_empty());
    b.decide(true);
    assert_eq!(b.exec.ran().len(), 1);
    let r = b.results();
    assert_eq!(text(&r[1]), "Exit code 0.\nOutput:\nbuilt\n");
    // A command that starts in a folder with no execute grant is refused
    // without asking, and so is one in a folder that is not linked.
    b.calls(&[
        ("run_command", "{\"path\":\"Notes\",\"command\":\"make\"}"),
        ("run_command", "{\"path\":\"/tmp\",\"command\":\"make\"}"),
        (
            "run_command",
            "{\"path\":\"Design/..\",\"command\":\"make\"}",
        ),
    ]);
    let r = b.results();
    assert_eq!(code(&r[2]), Some("files.not_linked"));
    assert_eq!(code(&r[3]), Some("files.not_linked"));
    assert_eq!(code(&r[4]), Some("files.outside_folder"));
    assert_eq!(b.requests().len(), 1);
    assert_eq!(b.exec.ran().len(), 1);
}

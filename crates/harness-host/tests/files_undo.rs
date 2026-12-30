// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `undo_change` through the host: offered with a write grant, and asked
//! every time, once, as a change that cannot be undone.

use harness_core::access::Scope;
use harness_core::*;
use harness_host::*;
use harness_toolkit::files::MemoryFs;
use harness_toolkit::Standing;
use std::sync::Arc;

fn design() -> Scope {
    Scope {
        kind: ScopeKind::Folder,
        id: "f1".into(),
        label: "Design".into(),
    }
}

struct Bench {
    m: MemoryHost,
    fs: Arc<MemoryFs>,
    a: Caller,
    shell: Caller,
    s: SessionId,
}

/// Design is linked; the app may read it, and change it when `write`,
/// without asking first.
fn bench(profile: Profile, write: bool) -> Bench {
    let fs = Arc::new(MemoryFs::new());
    fs.link("chat", "f1", "Design", false);
    fs.put("f1", "notes.md", "one\ntwo\n");
    let mut cfg = memory_config();
    cfg.profile = Some(profile);
    let m = MemoryHost::with_files(cfg, Some(fs.clone()));
    let mut effects = vec![Effect::ReadsPrivateData];
    if write {
        effects.push(Effect::ModifiesData);
    }
    for effect in effects {
        m.grants.issue(Standing {
            app: AppId::from("chat"),
            effect,
            scope: design(),
            ask_first: false,
        });
    }
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let shell = m.caller(&m.shell_token());
    let made = m
        .host
        .create_session(&a, &PresetId::from("test"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    Bench { m, fs, a, shell, s }
}

impl Bench {
    fn calls(&self, calls: &[(&str, &str)]) {
        // From the third turn on the requests pass the test preset's
        // 2,000-token budget: a summary step takes its own reply, not the
        // calls queued for the turn.
        let summary = "The notes were changed, and an undo was asked for.";
        self.m.model.text_on("summary", summary);
        self.m.model.calls(calls);
        let input = Input {
            content: vec![Block::text("Go on.")],
            client_ref: None,
            user_action: None,
            screen: false,
        };
        self.m
            .block_on(self.m.host.send(&self.a, &self.s, input))
            .unwrap();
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
        // The step's request; a title request after the turn offers none.
        let step = reqs.iter().rev().find(|r| !r.tools.is_empty());
        let step = step.expect("the model was offered tools");
        step.tools.iter().map(|t| t.name.clone()).collect()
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

// An edit needs no earlier read.
const WRITE: &str =
    "{\"path\":\"Design/notes.md\",\"find\":\"one\\ntwo\\n\",\"replace\":\"changed\\n\"}";
const UNDO: &str = "{\"path\":\"Design/notes.md\"}";

#[test]
fn an_undo_asks_under_a_standing_allow_and_a_deny_keeps_the_files() {
    let b = bench(Profile::Standard, true);
    b.calls(&[("edit_file", WRITE)]);
    assert!(
        b.requests().is_empty(),
        "the write runs on the standing allow"
    );
    assert_eq!(b.fs.get("f1", "notes.md").as_deref(), Some("changed\n"));
    assert!(b.offered().contains(&"undo_change".to_string()));
    b.calls(&[("undo_change", UNDO)]);
    let req = b.requests().pop().expect("the undo asks");
    assert_eq!(req.scope, Some(design()));
    assert_eq!(req.reversible, Some(false));
    assert_eq!(req.remember, Some(Remember::Once));
    assert_eq!(req.preview[0].value, "Edit of Design/notes.md");
    b.decide(false);
    assert_eq!(b.results().last().unwrap().outcome, ToolOutcome::Denied);
    assert_eq!(b.fs.get("f1", "notes.md").as_deref(), Some("changed\n"));
    // Asked again, and allowed: the file is as it was.
    b.calls(&[("undo_change", UNDO)]);
    assert_eq!(b.requests().len(), 2);
    b.decide(true);
    let done = b.results().pop().unwrap();
    assert_eq!(done.outcome, ToolOutcome::Ok);
    let meta = done.meta.expect("meta");
    assert!(meta.get("undid").and_then(Value::as_str).is_some());
    assert_eq!(b.fs.get("f1", "notes.md").as_deref(), Some("one\ntwo\n"));
    // Nothing is left to undo: refused without asking.
    b.calls(&[("undo_change", UNDO)]);
    assert_eq!(b.requests().len(), 2);
    let refused = b.results().pop().unwrap();
    let code = refused.error.map(|e| e.code);
    assert_eq!(code.as_deref(), Some("files.nothing_to_undo"));
}

#[test]
fn offered_with_a_write_grant_only_and_never_ahead_of_write_file() {
    let b = bench(Profile::Standard, false);
    b.calls(&[("read_file", UNDO)]);
    let offered = b.offered();
    assert!(offered.contains(&"read_file".to_string()));
    assert!(!offered.contains(&"undo_change".to_string()));
    // The smallest budget leaves the undo out first; its spec bytes then
    // leave write_file to be found through find_tool.
    let b = bench(Profile::Intel, true);
    b.calls(&[("read_file", UNDO)]);
    let offered = b.offered();
    assert!(offered.contains(&"find_tool".to_string()), "{offered:?}");
    assert!(!offered.contains(&"undo_change".to_string()));
}

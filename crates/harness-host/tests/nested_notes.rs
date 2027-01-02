// Copyright 2027 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Session-wide nested admissions through real file calls, compaction,
//! reopening the same store and rebuilding every model request.

use harness_core::access::Scope;
use harness_core::notes::NotesEntry;
use harness_core::*;
use harness_host::*;
use harness_toolkit::files::MemoryFs;
use harness_toolkit::{FilesKit, Standing};
use std::sync::Arc;

const PRESET: &str = r#"
id = "nested"
version = 1
class = "interactive"
[persona]
prompt = "You help."
[model]
id = "test:scripted"
[context]
instructions = true
[kits]
use = ["files"]
[limits]
tokens = 200000
steps = 8
wall_ms = 60000
[compaction]
budget_tokens = 6000
keep_turns = 1
[post_turn]
title = "off"
"#;

struct Rig {
    m: MemoryHost,
    fs: Arc<MemoryFs>,
    app: Caller,
    id: SessionId,
    seen: Vec<scripted::Seen>,
}

fn start(builder: MemoryHostBuilder, fs: &Arc<MemoryFs>) -> (MemoryHost, Caller) {
    let m = builder.kit(FilesKit::new(fs.clone())).build();
    for label in ["Design", "Code", "Project\"A", "Project'A"] {
        m.grants.issue(Standing {
            app: AppId::from("chat"),
            effect: Effect::ReadsPrivateData,
            scope: Scope {
                kind: ScopeKind::Folder,
                id: label.into(),
                label: label.into(),
            },
            ask_first: false,
        });
    }
    let app = m.caller(&m.app_token("chat", AppKind::FirstParty));
    (m, app)
}

impl Rig {
    fn new(profile: Option<Profile>) -> Self {
        let fs = Arc::new(MemoryFs::new());
        for folder in ["Design", "Code", "Project\"A", "Project'A"] {
            fs.link("chat", folder, folder, false);
        }
        let (m, app) = start(MemoryHost::builder().profile(profile), &fs);
        m.block_on(m.host.put_preset(&app, PRESET.to_owned()))
            .unwrap();
        let made = m
            .host
            .create_session(&app, &PresetId::from("nested"), CreateOptions::default());
        let id = m.block_on(made).unwrap();
        Self {
            m,
            app,
            fs,
            id,
            seen: Vec::new(),
        }
    }
    fn restart(self) -> Self {
        self.reopen(Some(Profile::Standard))
    }
    fn reopen(self, profile: Option<Profile>) -> Self {
        let Self {
            m,
            fs,
            id,
            mut seen,
            ..
        } = self;
        seen.extend(m.model.seen());
        let builder = MemoryHost::builder()
            .profile(profile)
            .restarted(m.store.clone(), m.presets.clone());
        drop(m);
        let (m, app) = start(builder, &fs);
        m.block_on(m.host.recover()).unwrap();
        Self {
            m,
            fs,
            id,
            app,
            seen,
        }
    }
    fn turn(&self) {
        let input = Input {
            content: vec![Block::text("Continue.")],
            client_ref: None,
            user_action: None,
        };
        self.m
            .block_on(self.m.host.send(&self.app, &self.id, input))
            .unwrap();
        self.m.run();
    }
    fn read(&self, folder: &str, dir: &str) {
        self.fs.put(folder, &format!("{dir}/plan.md"), "Plan.");
        let arg = serde_json::json!({"path": format!("{folder}/{dir}/plan.md")}).to_string();
        self.m.model.calls(&[("read_file", &arg)]);
        let from = self.log().len();
        self.turn();
        let log = self.log();
        let result = log[from..]
            .iter()
            .find_map(|e| match &e.event {
                Event::ToolResult(r) => Some(r),
                _ => None,
            })
            .expect("the read finished");
        assert_eq!(result.outcome, ToolOutcome::Ok, "{result:?}");
    }
    fn notes(&self, folder: &str, dir: &str, text: &str) {
        self.fs.put(folder, &format!("{dir}/AGENTS.md"), text);
    }
    fn remove(&self, dir: &str) {
        // The external owner removes the file and creates a directory of
        // the same name. No change goes through the session's file tools.
        let path = format!("{dir}/AGENTS.md");
        self.fs.mkdir("Design", &path);
        assert!(self.fs.get("Design", &path).is_none());
    }
    fn log(&self) -> Vec<SessionEvent> {
        self.m.log(&self.id)
    }
    fn placed(&self, folder: &str) -> Vec<NotesEntry> {
        harness_log::notes::recorded(&self.log())
            .into_iter()
            .filter(|e| e.folder == folder && e.shown > 0)
            .collect()
    }
    fn dirs(&self, folder: &str) -> Vec<String> {
        self.placed(folder).into_iter().map(|n| n.dir).collect()
    }
    fn lines(&self, needle: &str) -> usize {
        self.log()
            .iter()
            .filter(|e| matches!(&e.event,Event::System(s) if s.text.contains(needle)))
            .count()
    }
    fn notices(&self, folder: &str) -> usize {
        self.lines(&format!(
            "(more notes exist deeper in \"{folder}\"; read them with read_file)"
        ))
    }
    fn compact(&self) {
        let many: String = (0..2530)
            .map(|i| format!("w{} ", i * 7919 % 10007))
            .collect();
        self.m.model.text(&many);
        self.turn();
        self.turn();
        self.m
            .block_on(self.m.host.compact_session(&self.app, &self.id))
            .unwrap();
        self.m
            .model
            .text_on(scripted::SUMMARY, "Goal: plans. Done: read.");
        let from = self.log().len();
        self.turn();
        assert!(self.log()[from..]
            .iter()
            .any(|e| matches!(&e.event,Event::Compacted(c) if c.summary.is_some())));
    }
    fn parity(&self) {
        let log = self.log();
        let steps: Vec<_> = log
            .iter()
            .filter_map(|e| match &e.event {
                Event::StepStart(_) => e.step.as_ref(),
                _ => None,
            })
            .collect();
        let sent: Vec<_> = self
            .seen
            .iter()
            .cloned()
            .chain(self.m.model.seen())
            .collect();
        assert_eq!(steps.len(), sent.len());
        assert!(!sent.is_empty());
        for (step, seen) in steps.into_iter().zip(sent) {
            let replay = harness_log::request_for(&log, step).unwrap();
            assert!(
                seen.request.bytes() == replay.bytes(),
                "replay changed {step}"
            );
        }
    }
}

#[test]
fn nested_limits_survive_summary_and_reopening() {
    for restart in [false, true] {
        let r = Rig::new(Some(Profile::Standard));
        r.notes("Design", "api", "Root route rules.");
        r.notes("Design", "api/v2", "Older rule.");
        r.read("Design", "api/v2");
        assert!(r.dirs("Design").is_empty());
        r.turn();
        assert_eq!(r.dirs("Design"), ["api", "api/v2"]);
        r.compact();
        let r = if restart { r.restart() } else { r };
        // A new shallower directory cannot take a slot from a missing file.
        r.remove("api");
        r.notes("Design", "api/v2", "Current rule.");
        r.notes("Design", "docs", "Excess content.");
        r.read("Design", "docs");
        assert_eq!(r.dirs("Design"), ["api/v2"]);
        assert_eq!(r.lines("Current rule."), 1);
        r.turn();
        assert_eq!(r.dirs("Design"), ["api/v2"]);
        assert_eq!(r.notices("Design"), 1);
        r.notes("Design", "api", "Back again.");
        r.notes("Design", "api/v2", "New rule.");
        r.turn();
        assert_eq!(r.lines("New rule."), 1);
        assert_eq!(r.lines("Back again."), 1);
        assert_eq!(r.lines("Design/api/v2\" changed."), 1);
        r.remove("api");
        r.turn();
        assert_eq!(r.lines("Design/api\" no longer apply."), 1);
        let r = r.restart();
        r.turn();
        assert_eq!(r.notices("Design"), 1);
        assert_eq!(r.lines("Excess content."), 0);
        assert_eq!(r.dirs("Design"), ["api/v2"]);
        r.parity();
    }
}

#[test]
fn a_double_quote_and_an_apostrophe_retain_distinct_notices() {
    let r = Rig::new(Some(Profile::Standard));
    for folder in ["Project\"A", "Project'A"] {
        for dir in ["a", "b", "c"] {
            r.notes(folder, dir, "Folder note.");
            r.read(folder, dir);
        }
        r.turn();
        assert_eq!(r.dirs(folder), ["a", "b"]);
    }
    let r = r.restart();
    r.turn();
    assert_eq!(r.lines("(more notes exist deeper in "), 2);
    assert_eq!(r.notices("Project\\\"A"), 1);
    assert_eq!(r.notices("Project'A"), 1);
    r.parity();
}

#[test]
fn each_folder_has_its_own_slots_and_one_notice() {
    let r = Rig::new(Some(Profile::Standard));
    for folder in ["Design", "Code"] {
        for dir in ["a", "b", "c", "d"] {
            r.notes(folder, dir, &format!("File {folder} {dir}."));
            r.read(folder, dir);
        }
        r.turn();
        assert_eq!(r.dirs(folder), ["a", "b"]);
        assert_eq!(r.notices(folder), 1);
    }
    r.compact();
    let r = r.restart();
    r.turn();
    for folder in ["Design", "Code"] {
        assert_eq!(r.notices(folder), 1);
        assert_eq!(r.dirs(folder), ["a", "b"]);
        assert_eq!(r.lines(&format!("File {folder} c.")), 0);
    }
    r.parity();
}

#[test]
fn only_eligible_nonempty_notes_consume_slots_or_trigger_a_notice() {
    let r = Rig::new(Some(Profile::Standard));
    r.notes("Design", "blank", "  \n\t");
    r.fs.put_bytes("Design", "bad/AGENTS.md", &[0xff, 0xfe]);
    r.fs.put_hollow("Design", "large/AGENTS.md", 300_000);
    for dir in ["blank", "absent", "bad", "large"] {
        r.read("Design", dir);
    }
    for dir in ["first", "second"] {
        r.notes("Design", dir, "Real content.");
        r.read("Design", dir);
    }
    r.turn();
    assert_eq!(r.dirs("Design"), ["first", "second"]);
    assert_eq!(r.notices("Design"), 0);
    r.notes("Design", "blank", "Additional notes.");
    r.turn();
    assert_eq!(r.notices("Design"), 1);
    assert_eq!(r.lines("Additional notes."), 0);
    r.parity();
}

#[test]
fn high_allows_four_and_smaller_profiles_load_none() {
    for profile in [
        None,
        Some(Profile::Intel),
        Some(Profile::Low),
        Some(Profile::High),
    ] {
        let high = profile == Some(Profile::High);
        let r = Rig::new(if high {
            profile.clone()
        } else {
            Some(Profile::Standard)
        });
        for dir in ["a", "a/b", "a/b/c", "a/b/c/d", "a/b/c/d/e"] {
            r.notes("Design", dir, &"x".repeat(2300));
        }
        r.read("Design", "a/b/c/d/e");
        let r = if high { r } else { r.reopen(profile) };
        r.turn();
        if high {
            assert_eq!(r.dirs("Design"), ["a", "a/b", "a/b/c", "a/b/c/d"]);
            assert!(r
                .placed("Design")
                .iter()
                .all(|e| e.shown <= 2048 && !e.trusted));
            assert_eq!(r.notices("Design"), 1);
        } else {
            assert!(r.dirs("Design").is_empty());
            assert_eq!(r.notices("Design"), 0);
        }
        r.parity();
    }
}

#[test]
fn summary_does_not_replace_a_deep_admission_with_a_shallower_touch() {
    let r = Rig::new(Some(Profile::Standard));
    r.notes("Design", "api", "Root route rule.");
    r.notes("Design", "api/v2", "Nested route rule.");
    r.read("Design", "api/v2");
    r.notes("Design", "docs", "Shallower excess.");
    r.read("Design", "docs");
    assert_eq!(r.dirs("Design"), ["api", "api/v2"]);
    r.compact();
    r.turn();
    assert_eq!(r.dirs("Design"), ["api", "api/v2"]);
    assert_eq!(r.lines("Shallower excess."), 0);
    assert_eq!(r.notices("Design"), 1);
    r.parity();
}

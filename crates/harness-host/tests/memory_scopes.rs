// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where the memory tools may write: an agent's own notes, a revision
//! that names a memory in another place, and a session that read memory
//! it may not change, before and after the host starts again.

use harness_core::*;
use harness_host::*;
use harness_memory::contract::wait;
use harness_memory::{MemoryKind, Place};

fn preset(id: &str) -> String {
    format!("id = \"{id}\"\nversion = 1\nclass = \"interactive\"\n[persona]\nprompt = \"You help.\"\n[model]\nid = \"local:scripted\"\n[memory]\nenabled = true\n[limits]\ntokens = 100000\nsteps = 8\nwall_ms = 60000\n[post_turn]\ntitle = \"off\"\n")
}

struct Bench {
    m: MemoryHost,
    a: Caller,
    shell: Caller,
}

fn grant(user: UserMemory) -> Option<MemoryGrant> {
    Some(MemoryGrant { user, app: true })
}

/// A host over these stores, with the chat app's grant and its presets
/// `mem` and `other`.
fn host(m: MemoryHost, user: UserMemory, put_presets: bool) -> Bench {
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let shell = m.caller(&m.shell_token());
    m.scopes.set_memory(&AppId::from("chat"), grant(user));
    if put_presets {
        for id in ["mem", "other"] {
            m.block_on(m.host.put_preset(&a, preset(id))).unwrap();
        }
    }
    Bench { m, a, shell }
}

fn bench(user: UserMemory) -> Bench {
    host(MemoryHost::new(), user, true)
}

impl Bench {
    /// The same stores, as the engine starts the host again.
    fn restart(&self, user: UserMemory) -> Bench {
        let m = MemoryHost::builder()
            .restarted(self.m.store.clone(), self.m.presets.clone())
            .memory(self.m.memory.clone())
            .build();
        m.scopes.set_memory(&AppId::from("chat"), grant(user));
        m.block_on(m.host.recover()).unwrap();
        host(m, user, false)
    }

    fn create(&self, preset: &str) -> SessionId {
        let made =
            self.m
                .host
                .create_session(&self.a, &PresetId::from(preset), CreateOptions::default());
        self.m.block_on(made).unwrap()
    }

    fn say(&self, s: &SessionId, text: &str) {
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

    /// The model calls `memory_write` with `input`, in reply to `text`;
    /// the result.
    fn write(&self, s: &SessionId, input: Value, text: &str) -> ToolResult {
        let json = serde_json::to_string(&input).unwrap();
        self.m.model.calls(&[("memory_write", &json)]);
        self.say(s, text);
        let mut results = self.m.log(s).into_iter().filter_map(|e| match e.event {
            Event::ToolResult(r) => Some(r),
            _ => None,
        });
        results.next_back().expect("a result")
    }

    fn seq_of(&self, s: &SessionId, text: &str) -> Seq {
        let log = self.m.log(s);
        let found = log.iter().find(|e| match &e.event {
            Event::User(u) => u.content == vec![Block::text(text)],
            _ => false,
        });
        found.expect("the message is logged").seq
    }

    fn context_memory(&self, s: &SessionId) -> Vec<MemoryRef> {
        let log = self.m.log(s).into_iter();
        let mut ctx = log.filter_map(|e| match e.event {
            Event::System(x) if x.origin == SystemOrigin::Context => Some(x.memory),
            _ => None,
        });
        ctx.next_back().unwrap_or_default()
    }
}

fn code(r: &ToolResult) -> Option<&str> {
    r.error.as_ref().map(|e| e.code.as_str())
}

const SAID: &str = "Our club meets on the first Thursday of each month.";

fn app_write(_seq: Seq) -> Value {
    Value::object([
        ("text", Value::from("The club meets on the first Thursday.")),
        ("scope", Value::from("app")),
        ("quote", Value::from("first Thursday of each month")),
    ])
}

#[test]
fn an_agent_keeps_its_own_notes_without_evidence_for_its_next_sessions() {
    let b = bench(UserMemory::ReadWrite);
    let s = b.create("mem");
    let note = Value::object([
        (
            "text",
            Value::from("The person's build runs on the night shift."),
        ),
        ("scope", Value::from("agent")),
    ]);
    let r = b.write(&s, note, "Keep a note of that.");
    assert_eq!(r.outcome, ToolOutcome::Ok, "{r:?}");
    let kept = wait(b.m.memory.list(&Place::agent_of("chat", "mem")));
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].kind, MemoryKind::Note);
    // Without the person's words, the app's memory refuses it.
    let elsewhere = Value::object([
        ("text", Value::from("A note.")),
        ("scope", Value::from("app")),
    ]);
    assert_eq!(
        code(&b.write(&s, elsewhere, "Note it.")),
        Some("memory.no_evidence")
    );
    // The same agent's next session has the note; another agent's has not.
    let next = b.create("mem");
    b.say(&next, "Hello.");
    assert_eq!(b.context_memory(&next), vec![kept[0].reference.clone()]);
    let other = b.create("other");
    b.say(&other, "Hello.");
    assert!(b.context_memory(&other).is_empty());
}

#[test]
fn a_revision_must_stay_in_the_place_of_the_memory_it_revises() {
    let b = bench(UserMemory::ReadWrite);
    let s = b.create("mem");
    b.say(&s, SAID);
    let seq = b.seq_of(&s, SAID);
    let r = b.write(&s, app_write(seq), "Remember that.");
    assert_eq!(r.outcome, ToolOutcome::Ok, "{r:?}");
    let first = wait(b.m.memory.list(&Place::app("chat", None))).remove(0);
    // A revision to the user's memory of the app's memory finds no such
    // memory there, and the app's memory is left as it was.
    let mut moved = app_write(seq);
    if let Value::Object(fields) = &mut moved {
        fields.insert("scope".into(), Value::from("user"));
        fields.insert("replaces".into(), Value::from(first.reference.id.as_str()));
    }
    let r = b.write(&s, moved, "Remember it for every app.");
    assert_eq!(code(&r), Some("memory.not_found"), "{r:?}");
    assert!(wait(b.m.memory.list(&Place::user())).is_empty());
    let still = wait(b.m.memory.list(&Place::app("chat", None)));
    assert_eq!(still, vec![first]);
}

#[test]
fn a_session_that_read_memory_it_may_not_change_writes_none_after_a_restart() {
    // The person's memory is read-only for the app.
    let b = bench(UserMemory::Read);
    let put = MemoryPut {
        id: None,
        text: "Prefers short answers.".into(),
        kind: MemoryKind::Preference,
        scope: MemoryScope::User,
        app: None,
        agent: None,
        container: None,
    };
    let shared = b.m.block_on(b.m.host.memory_put(&b.shell, put)).unwrap();
    let id = shared.memory.reference.id.clone();
    let s = b.create("mem");
    b.say(&s, SAID);
    assert_eq!(b.context_memory(&s), vec![shared.memory.reference]);
    // Gone since, so no later turn places it again.
    b.m.block_on(b.m.host.memory_forget(&b.shell, &id)).unwrap();
    let seq = b.seq_of(&s, SAID);
    let r = b.write(&s, app_write(seq), "Remember that.");
    assert_eq!(code(&r), Some("memory.read_shared"), "{r:?}");

    // The host starts again: the log shows what the session read.
    let again = b.restart(UserMemory::Read);
    let r = again.write(&s, app_write(seq), "Remember that, please.");
    assert_eq!(code(&r), Some("memory.read_shared"), "{r:?}");
    assert!(wait(again.m.memory.list(&Place::app("chat", None))).is_empty());

    // A session that read only memory it may change still writes after a
    // restart.
    let own = again.create("mem");
    again.say(&own, SAID);
    let seq = again.seq_of(&own, SAID);
    let r = again.write(&own, app_write(seq), "Remember that.");
    assert_eq!(r.outcome, ToolOutcome::Ok, "{r:?}");
    let third = again.restart(UserMemory::Read);
    let r = third.write(&own, app_write(seq), "And again.");
    assert_eq!(r.outcome, ToolOutcome::Ok, "{r:?}");
}

fn context_text(b: &Bench, s: &SessionId) -> String {
    let log = b.m.log(s).into_iter();
    let mut ctx = log.filter_map(|e| match e.event {
        Event::System(x) if x.origin == SystemOrigin::Context => Some(x.text),
        _ => None,
    });
    ctx.next_back().unwrap_or_default()
}

#[test]
fn a_block_cut_to_the_budget_says_how_many_more_are_saved() {
    let b = bench(UserMemory::ReadWrite);
    for n in 0..200 {
        let text = format!(
            "Fact number {n} about the person, long enough to cost a few tokens in the block."
        );
        let w = harness_memory::Write::new(Place::user(), &text, 0);
        wait(b.m.memory.save(w)).unwrap();
    }
    let s = b.create("mem");
    b.say(&s, "Hello.");
    let placed = b.context_memory(&s).len();
    assert!(placed > 0 && placed < 200, "{placed} placed");
    // The record's text never holds the block (MEM-07.7); the request
    // ends the block with the line.
    let want = harness_core::memory::more_line(200 - placed as u32, true);
    let text = context_text(&b, &s);
    assert!(!text.contains(&want), "{text}");
    let reqs = b.m.model.requests.lock().unwrap();
    let json = String::from_utf8(reqs.last().unwrap().bytes()).unwrap();
    assert!(json.contains(&want), "{json}");
}

#[test]
fn a_memory_two_days_old_is_recalled_as_its_block_line() {
    let b = bench(UserMemory::ReadWrite);
    let put = MemoryPut {
        id: None,
        text: "Prefers short answers.".into(),
        kind: MemoryKind::Preference,
        scope: MemoryScope::User,
        app: None,
        agent: None,
        container: None,
    };
    let saved = b.m.block_on(b.m.host.memory_put(&b.shell, put)).unwrap();
    assert!(saved.memory.reference.id.as_str().starts_with("m_"));
    b.m.advance(2 * 86_400_000 + 60_000);
    let s = b.create("mem");
    b.m.model.requests.lock().unwrap().clear();
    b.say(&s, "Hello.");
    let reqs = b.m.model.requests.lock().unwrap();
    let json = String::from_utf8(reqs[0].bytes()).unwrap();
    // One `- <text>` line per entry, under the heading (MEM-07.5).
    let want = format!(
        "{}\\n- Prefers short answers.\\n",
        harness_core::memory::BLOCK_HEADING
    );
    assert!(json.contains(&want), "{json}");
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shell kit through the host (`docs/kits.md`): registered from
//! `Deps.exec`, offered where commands may run, asked for every time on
//! the person's machine, and stopped with its call and its session.

use harness_core::access::Scope;
use harness_core::*;
use harness_host::*;
use harness_toolkit::shell::{ExecBackend, ScriptedExec, Step};
use harness_toolkit::Standing;
use std::sync::Arc;

/// An interactive preset that names the shell kit.
const PRESET: &str = "id = \"coder\"\nversion = 1\nclass = \"interactive\"\n[persona]\nname = \"Coder\"\n[model]\nid = \"test:scripted\"\n[tools]\nallow = [\"now\"]\n[kits]\nuse = [\"shell\"]\n[limits]\ntokens = 100000\nsteps = 16\nwall_ms = 600000\n[policy]\nautonomy = \"supervised\"\n[post_turn]\ntitle = \"off\"\n";

fn design() -> Scope {
    Scope {
        kind: ScopeKind::Folder,
        id: "f1".into(),
        label: "Design".into(),
    }
}

struct Bench {
    m: MemoryHost,
    exec: Arc<ScriptedExec>,
    a: Caller,
    shell: Caller,
}

/// Design is linked for reading, writing and commands, the last two
/// marked "ask first".
fn bench_over(exec: ScriptedExec, execute: bool) -> Bench {
    let exec = Arc::new(exec);
    exec.on(
        "ls",
        Step::Exit {
            code: 0,
            output: "notes.md\n".into(),
        },
    );
    exec.on(
        "make serve",
        Step::Stay {
            first: "listening\n".into(),
            later: vec!["GET /\n".into()],
            exit: None,
        },
    );
    exec.on(
        "sleep 600",
        Step::Hang {
            output: String::new(),
        },
    );
    exec.on(
        "npm start",
        Step::Late {
            first: "ready\n".into(),
        },
    );
    let backend = exec.clone() as Arc<dyn ExecBackend>;
    let m = MemoryHost::with_backends(memory_config(), None, None, Some(backend));
    // The preset sets no persona text, so its requests have no system text.
    m.model.allow_empty_system();
    let mut grants = vec![
        (Effect::ReadsPrivateData, false),
        (Effect::ModifiesData, true),
    ];
    if execute {
        grants.push((Effect::ExecutesCode, true));
    }
    for (effect, ask_first) in grants {
        m.grants.issue(Standing {
            app: AppId::from("chat"),
            effect,
            scope: design(),
            ask_first,
        });
    }
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let shell = m.caller(&m.shell_token());
    m.block_on(m.host.put_preset(&a, PRESET.to_owned()))
        .unwrap();
    Bench { m, exec, a, shell }
}

fn bench() -> Bench {
    bench_over(ScriptedExec::host(), true)
}

impl Bench {
    fn create(&self, preset: &str) -> SessionId {
        let made =
            self.m
                .host
                .create_session(&self.a, &PresetId::from(preset), CreateOptions::default());
        self.m.block_on(made).unwrap()
    }

    fn say(&self, s: &SessionId) {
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
    fn calls(&self, s: &SessionId, tool: &str, input: &str) {
        self.m.model.calls(&[(tool, input)]);
        self.say(s);
    }

    fn run(&self, s: &SessionId, command: &str) {
        let input = format!("{{\"path\":\"Design\",\"command\":\"{command}\"}}");
        self.calls(s, "run_command", &input);
    }

    fn offered(&self, s: &SessionId) -> Vec<String> {
        self.m.model.requests.lock().unwrap().clear();
        self.say(s);
        let reqs = self.m.model.requests.lock().unwrap();
        reqs[0].tools.iter().map(|t| t.name.clone()).collect()
    }

    fn requests(&self, s: &SessionId) -> Vec<ApprovalRequest> {
        let log = self.m.log(s).into_iter();
        log.filter_map(|e| match e.event {
            Event::ApprovalRequest(r) => Some(r),
            _ => None,
        })
        .collect()
    }

    fn results(&self, s: &SessionId) -> Vec<ToolResult> {
        let log = self.m.log(s).into_iter();
        log.filter_map(|e| match e.event {
            Event::ToolResult(r) => Some(r),
            _ => None,
        })
        .collect()
    }

    fn decide(&self, s: &SessionId, allow: bool, remember: Option<Remember>) {
        let id = self.requests(s).pop().expect("a call asked").approval;
        let t = self.m.user_action(&self.shell, s, &id);
        let how = if allow {
            DecisionInput::Allow
        } else {
            DecisionInput::Deny
        };
        self.m
            .block_on(
                self.m
                    .host
                    .decide_approval(&self.shell, s, &id, how, remember, Some(t)),
            )
            .unwrap();
    }

    /// Every call in the log has exactly one result.
    fn one_result_per_call(&self, s: &SessionId) {
        let log = self.m.log(s);
        let calls = log.iter().filter_map(|e| match &e.event {
            Event::ToolCall(c) => Some(c.call.clone()),
            _ => None,
        });
        for call in calls {
            let n = log
                .iter()
                .filter(|e| matches!(&e.event, Event::ToolResult(r) if r.call == call))
                .count();
            assert_eq!(n, 1, "{}", call.as_str());
        }
    }
}

fn text(r: &ToolResult) -> &str {
    match r.content.first() {
        Some(Block::Text { text }) => text,
        _ => "",
    }
}

fn code(r: &ToolResult) -> Option<&str> {
    r.error.as_ref().map(|e| e.code.as_str())
}

const SHELL: [&str; 3] = ["run_command", "process_read", "process_stop"];

#[test]
fn the_kit_is_offered_only_where_commands_may_run() {
    let b = bench();
    let s = b.create("coder");
    let offered = b.offered(&s);
    for name in SHELL {
        assert!(offered.contains(&name.to_string()), "{name}");
    }
    // Without the grant to run commands no shell tool is offered, the
    // process tools included; nor without a backend.
    let b = bench_over(ScriptedExec::host(), false);
    let s = b.create("coder");
    assert!(!b.offered(&s).iter().any(|n| SHELL.contains(&n.as_str())));
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    m.block_on(m.host.put_preset(&a, PRESET.to_owned()))
        .unwrap();
    m.grants.issue(Standing {
        app: AppId::from("chat"),
        effect: Effect::ExecutesCode,
        scope: design(),
        ask_first: true,
    });
    let s = m
        .block_on(
            m.host
                .create_session(&a, &PresetId::from("coder"), CreateOptions::default()),
        )
        .unwrap();
    let hi = Input {
        content: vec![Block::text("Hi")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    m.block_on(m.host.send(&a, &s, hi)).unwrap();
    let reqs = m.model.requests.lock().unwrap();
    assert!(!reqs[0]
        .tools
        .iter()
        .any(|t| SHELL.contains(&t.name.as_str())));
}

#[test]
fn every_command_asks_with_the_whole_command_and_offers_only_once() {
    let b = bench();
    let s = b.create("coder");
    let long = format!("ls {}", "docs/".repeat(300));
    b.exec.on(
        &long,
        Step::Exit {
            code: 0,
            output: "a\n".into(),
        },
    );
    b.run(&s, &long);
    let req = b.requests(&s).remove(0);
    assert_eq!(req.rule, ApprovalRule::ExecutesCode);
    assert_eq!(req.scope, Some(design()));
    assert_eq!(req.preview[0].label, "Command");
    assert_eq!(req.preview[0].value, long, "the whole command, never cut");
    assert_eq!(req.remember, Some(Remember::Once));
    assert_eq!(req.reversible, Some(false));
    assert!(b.exec.ran().is_empty(), "nothing runs before the answer");
    // Asking to remember for longer is held to once: nothing is kept.
    b.decide(&s, true, Some(Remember::Always));
    let decided = b.m.log(&s).iter().find_map(|e| match &e.event {
        Event::ApprovalDecision(d) => Some(d.remember.clone()),
        _ => None,
    });
    assert_eq!(decided, Some(None));
    let r = b.results(&s);
    assert_eq!(r[0].outcome, ToolOutcome::Ok);
    assert_eq!(text(&r[0]), "Exit code 0.\nOutput:\na\n");
    let meta = r[0].meta.as_ref().expect("a shell result carries meta");
    assert_eq!(meta.get("backend").and_then(Value::as_str), Some("host"));
    assert_eq!(meta.get("scope").and_then(Value::as_str), Some("f1"));

    // The command set both session flags: the next one asks under the
    // three-flag rule, again for once only.
    b.run(&s, "ls");
    let req = b.requests(&s).remove(1);
    assert_eq!(req.rule, ApprovalRule::ThreeFlag);
    assert_eq!(req.remember, Some(Remember::Once));
    assert_eq!(req.preview[0].value, "ls");
    b.decide(&s, true, None);
    // And the one after asks again: nothing was remembered.
    b.run(&s, "ls");
    assert_eq!(b.requests(&s).len(), 3);
    b.decide(&s, true, None);
    assert_eq!(b.exec.ran().len(), 3);
    b.one_result_per_call(&s);
}

#[test]
fn a_standing_allow_does_not_stop_the_question() {
    let b = bench();
    b.m.grants.issue(Standing {
        app: AppId::from("chat"),
        effect: Effect::ExecutesCode,
        scope: design(),
        ask_first: false,
    });
    let s = b.create("coder");
    b.run(&s, "ls");
    assert_eq!(b.requests(&s)[0].rule, ApprovalRule::ExecutesCode);
    assert!(b.exec.ran().is_empty());
}

#[test]
fn a_denial_is_a_readable_result_and_nothing_runs() {
    let b = bench();
    let s = b.create("coder");
    b.run(&s, "ls");
    b.decide(&s, false, None);
    let r = b.results(&s);
    assert_eq!(r[0].outcome, ToolOutcome::Denied);
    assert!(!text(&r[0]).is_empty());
    assert!(b.exec.ran().is_empty());
    // A marked command shows its warning on the request.
    b.run(&s, "sudo rm -rf build");
    let req = b.requests(&s).remove(1);
    assert_eq!(req.preview[2].label, "Warning");
    assert!(req.preview[2].value.contains("administrator"));
}

#[test]
fn a_command_over_the_limit_is_refused_before_any_approval() {
    let b = bench();
    let s = b.create("coder");
    b.run(&s, &"a".repeat(2001));
    let r = b.results(&s);
    assert_eq!(code(&r[0]), Some("shell.too_long"));
    assert!(b.requests(&s).is_empty());
    // So is a folder where commands may not run, and an unknown process.
    b.calls(
        &s,
        "run_command",
        "{\"path\":\"Photos\",\"command\":\"ls\"}",
    );
    b.calls(&s, "process_read", "{\"process\":\"p1\"}");
    let r = b.results(&s);
    assert_eq!(code(&r[1]), Some("files.not_linked"));
    assert_eq!(code(&r[2]), Some("shell.unknown_process"));
    assert!(b.requests(&s).is_empty());
    assert!(b.exec.ran().is_empty());
}

#[test]
fn a_command_past_its_wait_becomes_a_process_that_is_read_and_stopped() {
    let b = bench();
    let s = b.create("coder");
    b.run(&s, "make serve");
    b.decide(&s, true, None);
    let p1 = "{\"process\":\"p1\"}";
    // Reading and stopping a process do not ask.
    b.calls(&s, "process_read", p1);
    b.calls(&s, "process_read", p1);
    b.calls(&s, "process_stop", p1);
    b.calls(&s, "process_read", p1);
    assert_eq!(b.requests(&s).len(), 1);
    let r = b.results(&s);
    assert!(text(&r[0]).starts_with("Still running after 10 s, as process p1."));
    assert!(text(&r[0]).ends_with("Output so far:\nlistening\n"));
    let meta = r[0].meta.as_ref().unwrap();
    assert_eq!(meta.get("process").and_then(Value::as_str), Some("p1"));
    assert_eq!(
        text(&r[1]),
        "Process p1 is still running.\nNew output:\nGET /\n"
    );
    assert_eq!(text(&r[2]), "Process p1 is still running. No new output.");
    assert_eq!(text(&r[3]), "Stopped process p1. No new output.");
    assert_eq!(code(&r[4]), Some("shell.unknown_process"));
    assert_eq!(b.exec.alive(), 0);
    b.one_result_per_call(&s);
}

#[test]
fn a_confined_command_without_the_network_runs_without_asking() {
    let b = bench_over(ScriptedExec::cell(), true);
    let s = b.create("coder");
    b.run(&s, "ls");
    b.run(&s, "ls");
    // Both session flags are set by the first; the second still runs.
    assert!(b.requests(&s).is_empty());
    let r = b.results(&s);
    assert_eq!(
        (r[0].outcome.clone(), r[1].outcome.clone()),
        (ToolOutcome::Ok, ToolOutcome::Ok)
    );
    let meta = r[1].meta.as_ref().unwrap();
    assert_eq!(meta.get("backend").and_then(Value::as_str), Some("cell"));
    assert_eq!(b.exec.last_confinement().map(|c| c.network), Some(false));
    // With the web grant the command can reach out, and the flags are
    // set: it asks under the three-flag rule.
    b.m.grants.issue(Standing {
        app: AppId::from("chat"),
        effect: Effect::IngestsUntrustedContent,
        scope: Scope {
            kind: ScopeKind::Web,
            id: "pages".into(),
            label: "the web".into(),
        },
        ask_first: false,
    });
    b.run(&s, "ls");
    let req = b.requests(&s).remove(0);
    assert_eq!(req.rule, ApprovalRule::ThreeFlag);
    assert_eq!(req.remember, Some(Remember::Once));
}

#[test]
fn a_fifth_process_in_one_session_is_refused() {
    let b = bench_over(ScriptedExec::cell(), true);
    let s = b.create("coder");
    for _ in 0..5 {
        b.run(&s, "make serve");
    }
    let r = b.results(&s);
    assert!(r[..4].iter().all(|r| r.outcome == ToolOutcome::Ok));
    assert_eq!(code(&r[4]), Some("shell.too_many"));
    assert_eq!(b.exec.alive(), 4);
    let listed = r[3].meta.as_ref().and_then(|m| m.get("processes"));
    assert!(matches!(listed, Some(Value::Array(a)) if a.len() == 4));
}

#[test]
fn a_cancel_during_a_command_gives_one_cancelled_result_and_a_stop_request() {
    let b = bench();
    let s = b.create("coder");
    b.run(&s, "sleep 600");
    b.decide(&s, true, None);
    assert_eq!(b.exec.alive(), 1, "the command is waiting");
    assert!(b.results(&s).is_empty());
    b.m.block_on(b.m.host.cancel(&b.a, &s)).unwrap();
    b.m.run();
    let r = b.results(&s);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].outcome, ToolOutcome::Cancelled);
    let call = r[0].call.clone();
    assert_eq!(b.exec.cancels(), [(s.clone(), call)]);
    assert_eq!(b.exec.alive(), 0, "no command is left running");
    b.one_result_per_call(&s);
    // The session goes on.
    b.run(&s, "ls");
    b.decide(&s, true, None);
    assert_eq!(b.results(&s)[1].outcome, ToolOutcome::Ok);
    b.one_result_per_call(&s);
}

#[test]
fn a_command_still_waited_on_at_the_hang_time_is_stopped_and_times_out() {
    let b = bench();
    let s = b.create("coder");
    b.run(&s, "sleep 600");
    b.decide(&s, true, None);
    assert_eq!(b.exec.alive(), 1, "the command is waiting");
    b.m.model.text("It took too long.");
    // Past the preset's hang time: the call is answered with a timeout,
    // its command is asked to stop, and the session stays open.
    b.m.advance(301_000);
    let r = b.results(&s);
    assert_eq!(r.len(), 1);
    assert_eq!(code(&r[0]), Some("tool.timeout"));
    assert_eq!(b.exec.cancels(), [(s.clone(), r[0].call.clone())]);
    assert_eq!(b.exec.alive(), 0, "no command is left running");
    b.one_result_per_call(&s);
    b.run(&s, "ls");
    b.decide(&s, true, None);
    assert_eq!(b.results(&s)[1].outcome, ToolOutcome::Ok);
}

/// A cancel at each moment of a call: while it waits for the person,
/// while the command runs, and after it ended. Every call has exactly
/// one result and nothing is left waiting.
#[test]
fn a_cancel_at_any_moment_leaves_one_result_per_call() {
    for command in ["sleep 600", "ls", "make serve"] {
        for moment in 0..3 {
            let b = bench();
            let s = b.create("coder");
            b.run(&s, command);
            if moment >= 1 {
                b.decide(&s, true, None);
            }
            if moment == 2 && command == "sleep 600" {
                continue;
            }
            b.m.block_on(b.m.host.cancel(&b.a, &s)).unwrap();
            b.m.run();
            b.one_result_per_call(&s);
            let r = b.results(&s);
            assert_eq!(r.len(), 1, "{command} at {moment}");
            if moment == 0 {
                assert!(b.exec.ran().is_empty(), "a cancelled question runs nothing");
            }
            let processes = b.exec.processes(&s).len();
            assert_eq!(b.exec.alive(), processes, "{command} at {moment}");
        }
    }
}

#[test]
fn a_purge_ends_the_sessions_processes_and_waiting_commands() {
    let b = bench();
    let s = b.create("coder");
    b.run(&s, "make serve");
    b.decide(&s, true, None);
    b.run(&s, "sleep 600");
    b.decide(&s, true, None);
    assert_eq!(b.exec.alive(), 2);
    b.m.block_on(b.m.host.purge(&b.shell, &AppId::from("chat")))
        .unwrap();
    assert_eq!(b.exec.alive(), 0);
    assert!(b.exec.processes(&s).is_empty());
}

/// The command is a process by the time the cancel comes, but its call
/// has not been given the id: the call ends it, since the cancelled
/// result names no process.
#[test]
fn a_cancel_after_the_deadline_leaves_no_process_without_an_id() {
    let b = bench();
    let s = b.create("coder");
    b.run(&s, "npm start");
    b.decide(&s, true, None);
    let call = b.requests(&s)[0]
        .call
        .clone()
        .expect("the request names its call");
    assert!(b.exec.deadline(&s, &call));
    assert_eq!(b.exec.processes(&s).len(), 1);
    b.m.block_on(b.m.host.cancel(&b.a, &s)).unwrap();
    b.m.run();
    let r = b.results(&s);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].outcome, ToolOutcome::Cancelled);
    assert_eq!(b.exec.stops(), [(s.clone(), "p1".to_owned())]);
    assert_eq!(b.exec.alive(), 0);
    b.one_result_per_call(&s);
}

/// One session with a process and an idle turn, one with a command its
/// call waits on.
fn two_busy_sessions(b: &Bench) -> (SessionId, SessionId) {
    let (s, t) = (b.create("coder"), b.create("coder"));
    b.run(&s, "make serve");
    b.decide(&s, true, None);
    b.run(&t, "sleep 600");
    b.decide(&t, true, None);
    assert_eq!(b.exec.alive(), 2);
    assert_eq!(b.exec.processes(&s).len(), 1);
    (s, t)
}

#[test]
fn a_shutdown_ends_every_process_and_waiting_command() {
    let b = bench();
    let (s, t) = two_busy_sessions(&b);
    b.m.block_on(b.m.host.shutdown());
    assert_eq!(b.exec.alive(), 0);
    assert!(b.exec.processes(&s).is_empty());
    assert!(b.exec.processes(&t).is_empty());
    b.one_result_per_call(&s);
    b.one_result_per_call(&t);
}

#[test]
fn archiving_a_session_ends_its_processes_and_no_others() {
    let b = bench();
    let (s, t) = two_busy_sessions(&b);
    // Taking a session out of the archive ends nothing.
    b.m.block_on(b.m.host.archive_session(&b.a, &s, false))
        .unwrap();
    assert_eq!(b.exec.alive(), 2);
    b.m.block_on(b.m.host.archive_session(&b.a, &s, true))
        .unwrap();
    assert!(b.exec.processes(&s).is_empty());
    assert_eq!(b.exec.alive(), 1, "the other session's command runs on");
    // A command an archived session's call waits on ends too.
    b.m.block_on(b.m.host.archive_session(&b.a, &t, true))
        .unwrap();
    b.m.run();
    assert_eq!(b.exec.alive(), 0);
    let r = b.results(&t);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].outcome, ToolOutcome::Cancelled);
    b.one_result_per_call(&t);
}

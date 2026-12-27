// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! kits-shell: the shell kit on the person's machine. Every command asks
//! and offers "once" only, first under the code rule and, once a command
//! has set both session flags, under the three-flag rule. The request
//! shows the whole command and marks a pattern known to do harm. A denial
//! is a readable result. A command that outlives its wait becomes a
//! process that is read twice and stopped. A command the person stops has
//! exactly one result, cancelled.
//!
//! The results are what the tools return over [`SCRIPT`];
//! harness-toolkit's tests replay every recorded call to check.

use super::build::*;
use crate::recorder::{Ctx, Recorder};
use harness_core::access::{PreviewItem, Scope};
use harness_core::shell::SHELL_SPECS;
use harness_core::*;

/// The folder linked for commands, as (id, label).
pub const FOLDER: (&str, &str) = ("f1", "Design");

/// What a scripted command does.
#[derive(Clone, Copy, Debug)]
pub enum Does {
    /// Ends with this exit code and output.
    Exit(i32, &'static str),
    /// Outlives its wait: the output so far, then what each read finds.
    Stay(&'static str, &'static [&'static str]),
    /// Waits until it is stopped.
    Hang,
}

/// The commands of the session and what each does.
pub const SCRIPT: &[(&str, Does)] = &[
    ("make test", Does::Exit(0, "12 tests passed in 48 ms\n")),
    ("rm -rf build", Does::Exit(0, "")),
    (
        "make serve",
        Does::Stay("Listening on http://localhost:3000\n", &["GET / 200 4ms\n"]),
    ),
    ("make deploy", Does::Hang),
];

/// The result cap the session's tools were given.
pub const CAP: usize = 8 * 1024;

pub(super) fn spec(name: &str) -> ToolSpec {
    SHELL_SPECS
        .iter()
        .find(|s| s.name == name)
        .map(|s| s.tool_spec())
        .unwrap_or_else(|| panic!("{name} is a shell tool"))
}

fn offered() -> Vec<ToolSpec> {
    SHELL_SPECS.iter().map(|k| k.tool_spec()).collect()
}

pub(super) fn args<const N: usize>(pairs: [(&str, &str); N]) -> Value {
    Value::object(pairs.map(|(k, v)| (k, Value::from(v))))
}

fn run_in(command: &str) -> Value {
    args([("path", FOLDER.1), ("command", command)])
}

pub(super) fn item(label: &str, value: &str) -> PreviewItem {
    PreviewItem {
        label: label.into(),
        value: value.into(),
    }
}

/// The meta a shell result carries: the scope, the backend, the facts of
/// this call, and the processes the session has running after it.
pub(super) fn meta<const N: usize>(
    facts: [(&str, Value); N],
    running: &[(&str, &str)],
) -> Option<Value> {
    let listed = running.iter().map(|(id, command)| {
        Value::object([
            ("process", Value::from(*id)),
            ("command", Value::from(*command)),
        ])
    });
    let mut all = vec![
        ("scope", Value::from(FOLDER.0)),
        ("backend", Value::from("host")),
        ("processes", Value::Array(listed.collect())),
    ];
    all.extend(facts);
    Some(Value::object(all))
}

/// The limits the first result of a session names.
pub(super) fn limits() -> (&'static str, Value) {
    use harness_core::shell::{KEPT_S, LIFE_S, SILENCE_S};
    let n = |v: u64| Value::from(v);
    let all = [
        ("life_s", n(LIFE_S)),
        ("silence_s", n(SILENCE_S)),
        ("kept_s", n(KEPT_S)),
    ];
    ("limits", Value::object(all))
}

pub(super) fn open(r: &mut Recorder, s: &mut Ctx, says: &str, first: bool) {
    r.turn(s, Cause::User, None);
    r.user(s, says);
    r.context_with(s, None, vec![FOLDER.1.to_owned()]);
    r.step(s, Purpose::Reply, first.then(offered));
    r.reply(s, text("On it."), StopReason::ToolUse, None);
}

/// The next step of the same turn, after the results of the last.
pub(super) fn next(r: &mut Recorder, s: &mut Ctx, says: &str) {
    r.end_step(s, StepOutcome::ToolCalls);
    r.step(s, Purpose::Reply, None);
    r.reply(s, text(says), StopReason::ToolUse, None);
}

pub(super) fn close(r: &mut Recorder, s: &mut Ctx, answer: &str) {
    r.end_step(s, StepOutcome::ToolCalls);
    r.step(s, Purpose::Reply, None);
    r.reply(s, text(answer), StopReason::End, None);
    r.end_step(s, StepOutcome::Complete);
    r.end_turn(s, TurnStop::Done, None);
    r.advance(20_000);
}

/// A command: its call, the request with the whole command, and the
/// person's answer. Nothing is remembered, whatever the answer.
pub(super) fn asked(
    r: &mut Recorder,
    s: &mut Ctx,
    id: &str,
    command: &str,
    rule: ApprovalRule,
    warning: Option<&str>,
    decision: Decision,
) {
    let mut preview = vec![item("Command", command), item("Folder", FOLDER.1)];
    preview.extend(warning.map(|w| item("Warning", w)));
    ask(
        r,
        s,
        (id, "run_command", run_in(command)),
        preview,
        rule,
        decision,
    );
}

/// A shell call `(id, tool, input)`, its request with `preview`, and the
/// person's answer, once.
pub(super) fn ask(
    r: &mut Recorder,
    s: &mut Ctx,
    (id, tool, input): (&str, &str, Value),
    preview: Vec<PreviewItem>,
    rule: ApprovalRule,
    decision: Decision,
) {
    let tool = spec(tool);
    r.call(s, call(id, &tool, input.clone(), None));
    let approval = ApprovalId::new(r.id("apv"));
    let summary = format!(
        "{} {}",
        tool.name,
        serde_json::to_string(&input).unwrap_or_default()
    );
    r.emit(
        s,
        Event::ApprovalRequest(ApprovalRequest {
            approval: approval.clone(),
            call: Some(CallId::from(id)),
            summary,
            rule,
            effects: tool.effects.clone(),
            expires_at: Some(r.now() + 600_000),
            scope: Some(Scope {
                kind: ScopeKind::Folder,
                id: FOLDER.0.into(),
                label: FOLDER.1.into(),
            }),
            preview,
            reversible: Some(false),
            remember: Some(Remember::Once),
            confirm: None,
            calls: Vec::new(),
        }),
    );
    r.advance(4_000);
    r.emit(
        s,
        Event::ApprovalDecision(ApprovalDecision {
            approval,
            decision,
            basis: Basis::User,
            by: by(DeciderScope::Shell, None),
            answer: None,
            reason: None,
            remember: None,
        }),
    );
}

pub(super) fn done(
    r: &mut Recorder,
    s: &mut Ctx,
    id: &str,
    out: &str,
    meta: Option<Value>,
    ms: u64,
) {
    let done = ToolResult {
        meta,
        ..result(id, ToolOutcome::Ok, text(out))
    };
    r.result(s, done, ms);
}

/// A call on process p1 and its result.
fn process(r: &mut Recorder, s: &mut Ctx, id: &str, tool: &str, out: &str, running: bool) {
    r.call(s, call(id, &spec(tool), args([("process", "p1")]), None));
    let listed: &[(&str, &str)] = if running {
        &[("p1", "make serve")]
    } else {
        &[]
    };
    let p1 = ("process", Value::from("p1"));
    let facts = if running {
        let no = || Value::from(false);
        meta([p1, ("terminal", no()), ("waiting", no())], listed)
    } else {
        meta([p1, ("ended", Value::from(true))], listed)
    };
    done(r, s, id, out, facts, 15);
}

/// The fixture's events.
pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "chat", Profile::Standard);
    let path = || ("path", Value::from(FOLDER.1));

    // Turn 1: the first command asks under the code rule.
    open(&mut r, &mut s, "Run the tests in Design.", true);
    asked(
        &mut r,
        &mut s,
        "cal_0001",
        "make test",
        ApprovalRule::ExecutesCode,
        None,
        Decision::Allow,
    );
    done(
        &mut r,
        &mut s,
        "cal_0001",
        "Exit code 0.\nOutput:\n12 tests passed in 48 ms\n",
        meta([path(), ("exit_code", Value::from(0u64)), limits()], &[]),
        1_900,
    );
    close(&mut r, &mut s, "All 12 tests pass.");

    // Turn 2: the command set both session flags, so the next one asks
    // under the three-flag rule. It is marked, and the person denies it.
    open(&mut r, &mut s, "Clear out the old build.", false);
    asked(
        &mut r,
        &mut s,
        "cal_0002",
        "rm -rf build",
        ApprovalRule::ThreeFlag,
        Some("Deletes files and folders for good, not to the Trash."),
        Decision::Deny,
    );
    r.result(
        &mut s,
        result(
            "cal_0002",
            ToolOutcome::Denied,
            text("The person denied this action. Do not retry it unless they ask."),
        ),
        0,
    );
    close(
        &mut r,
        &mut s,
        "Understood, I left the build folder as it is.",
    );

    // Turn 3: a command that outlives its wait becomes a process.
    open(
        &mut r,
        &mut s,
        "Start the site and check that it answers.",
        false,
    );
    asked(
        &mut r,
        &mut s,
        "cal_0003",
        "make serve",
        ApprovalRule::ThreeFlag,
        None,
        Decision::Allow,
    );
    done(
        &mut r,
        &mut s,
        "cal_0003",
        "Still running after 10 s, as process p1. Read more with process_read; end it with process_stop.\nOutput so far:\nListening on http://localhost:3000\n",
        meta(
            [
                path(),
                ("process", Value::from("p1")),
                ("terminal", Value::from(false)),
                ("waiting", Value::from(false)),
            ],
            &[("p1", "make serve")],
        ),
        10_000,
    );
    next(&mut r, &mut s, "It is up. Let me see what it logs.");
    process(
        &mut r,
        &mut s,
        "cal_0004",
        "process_read",
        "Process p1 is still running.\nNew output:\nGET / 200 4ms\n",
        true,
    );
    next(&mut r, &mut s, "One request answered. Once more.");
    process(
        &mut r,
        &mut s,
        "cal_0005",
        "process_read",
        "Process p1 is still running. No new output.",
        true,
    );
    next(&mut r, &mut s, "Nothing new. I will stop it.");
    process(
        &mut r,
        &mut s,
        "cal_0006",
        "process_stop",
        "Stopped process p1. No new output.",
        false,
    );
    close(
        &mut r,
        &mut s,
        "The site started and answered a request with 200. I stopped it again.",
    );

    // Turn 4: the person stops a command while it runs: one result.
    open(&mut r, &mut s, "Deploy it.", false);
    asked(
        &mut r,
        &mut s,
        "cal_0007",
        "make deploy",
        ApprovalRule::ThreeFlag,
        None,
        Decision::Allow,
    );
    r.advance(6_000);
    r.emit(
        &s,
        Event::ToolResult(result(
            "cal_0007",
            ToolOutcome::Cancelled,
            text("The call was cancelled before it finished."),
        )),
    );
    r.end_step(&mut s, StepOutcome::Cancelled);
    r.end_turn(&mut s, TurnStop::Cancelled, Some("Stopped by the person."));
    r.finish()
}

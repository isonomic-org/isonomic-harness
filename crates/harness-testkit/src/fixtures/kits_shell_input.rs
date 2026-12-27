// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! kits-shell-input: input to running commands on the person's machine.
//! The system text names the shell. A command started with input waits on
//! a prompt and is answered with `process_write`, which asks with its own
//! card. A command started in the background ends between turns, and the
//! next request carries the notice. A password prompt is left to the
//! person: the model's write is refused without asking, the person types
//! (the log holds the length only) and then stops the process. Long
//! output is cut, and the cut names the kept result.

use super::build::*;
use super::kits_shell::{args, ask, close, done, item, limits, meta, next, open, FOLDER};
use crate::recorder::{Ctx, Recorder};
use harness_core::process::{EndReason, ProcessEnded, ProcessStopped, ProcessTyped, StoppedBy};
use harness_core::*;

/// The shell line of the session's system text.
pub const SHELL_LINE: &str = "Commands run with sh on Linux, each in a fresh shell. Use the path field, not cd. Quote names with spaces.";

const INPUT: (&str, &str) = (
    "Takes input",
    "The assistant can type into it later, asking each time",
);

/// `run_command` with `extra` fields, asked once and allowed.
fn run(r: &mut Recorder, s: &mut Ctx, id: &str, command: &str, extra: (&str, Value)) {
    let input = Value::object([
        ("path", Value::from(FOLDER.1)),
        ("command", Value::from(command)),
        extra.clone(),
    ]);
    let mut preview = vec![item("Command", command), item("Folder", FOLDER.1)];
    preview.push(match extra.0 {
        "input" => item(INPUT.0, INPUT.1),
        _ => item("Keeps running", "Stays on after it starts"),
    });
    let rule = if id == "cal_0001" {
        ApprovalRule::ExecutesCode
    } else {
        ApprovalRule::ThreeFlag
    };
    ask(
        r,
        s,
        (id, "run_command", input),
        preview,
        rule,
        Decision::Allow,
    );
}

/// The facts of a command that is now process `id`.
fn waiting(id: &str, terminal: bool) -> [(&'static str, Value); 4] {
    [
        ("path", Value::from(FOLDER.1)),
        ("process", Value::from(id)),
        ("terminal", Value::from(terminal)),
        ("waiting", Value::from(terminal)),
    ]
}

/// The fixture's events.
pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "chat", Profile::Standard);
    r.preset_prompt(&mut s, SHELL_LINE);

    // Turn 1: a command that asks a question, answered by the model.
    open(&mut r, &mut s, "Run the install script in Design.", true);
    run(
        &mut r,
        &mut s,
        "cal_0001",
        "sh install.sh",
        ("input", Value::from(true)),
    );
    let [a, b, c, d] = waiting("p1", true);
    let facts = meta([a, b, c, d, limits()], &[("p1", "sh install.sh")]);
    let out = "Waiting for input after 0 s, as process p1. Answer with process_write.\nOutput so far:\nContinue? [y/N] ";
    done(&mut r, &mut s, "cal_0001", out, facts, 400);
    next(&mut r, &mut s, "It asks to continue.");
    let write = args([("process", "p1"), ("text", "y")]);
    let card = vec![
        item("Process", "p1: sh install.sh"),
        item("Running for", "4 seconds"),
        item("Waiting on", "Continue? [y/N]"),
        item("Text", "y"),
        item("Key", "Enter"),
        item(
            "Note",
            "The process may have changed folder or state since its command was approved.",
        ),
    ];
    let rule = ApprovalRule::ThreeFlag;
    ask(
        &mut r,
        &mut s,
        ("cal_0002", "process_write", write),
        card,
        rule,
        Decision::Allow,
    );
    let facts = meta(
        [("process", Value::from("p1")), ("ended", Value::from(true))],
        &[],
    );
    let out = "Sent to process p1.\nProcess p1 ended with exit code 0.\nNew output:\ny\ndone\n";
    done(&mut r, &mut s, "cal_0002", out, facts, 300);
    close(&mut r, &mut s, "The install finished.");

    // Turn 2: a server started in the background ends between turns.
    open(&mut r, &mut s, "Start the dev server.", false);
    let wait = ("wait_seconds", Value::from(0u64));
    run(&mut r, &mut s, "cal_0003", "npm run dev", wait);
    let [a, b, c, d] = waiting("p2", false);
    let facts = meta([a, b, c, d], &[("p2", "npm run dev")]);
    let out = "Started as process p2. Read it with process_read; end it with process_stop.\nNo output yet.";
    done(&mut r, &mut s, "cal_0003", out, facts, 200);
    close(&mut r, &mut s, "The dev server is starting as p2.");
    let ended = ProcessEnded {
        process: "p2".into(),
        code: Some(1),
        reason: EndReason::Exit,
    };
    r.emit(&s, Event::ProcessEnded(ended));
    r.advance(5_000);

    // Turn 3: a password prompt is the person's to answer; they type and
    // then stop it while the turn goes on.
    open(
        &mut r,
        &mut s,
        "List the protected folder, then the build log.",
        false,
    );
    let input = ("input", Value::from(true));
    run(&mut r, &mut s, "cal_0004", "sudo -k ls", input);
    let [a, b, c, d] = waiting("p3", true);
    let facts = meta([a, b, c, d], &[("p3", "sudo -k ls")]);
    let out = "Waiting for input after 0 s, as process p3. Answer with process_write.\nOutput so far:\n[sudo] password for kim: ";
    done(&mut r, &mut s, "cal_0004", out, facts, 300);
    next(&mut r, &mut s, "It asks for a password.");
    let write = args([("process", "p3"), ("text", "letmein")]);
    let tool = super::kits_shell::spec("process_write");
    r.call(&mut s, call("cal_0005", &tool, write, None));
    let said = "p3 is asking for a password. The person can type it; wait with process_read.";
    let mut refused = result("cal_0005", ToolOutcome::Error, text(said));
    refused.error = Some(ErrorInfo::new("shell.secret_prompt", said));
    r.result(&mut s, refused, 0);
    r.end_step(&mut s, StepOutcome::ToolCalls);
    let typed = ProcessTyped {
        process: "p3".into(),
        chars: 12,
    };
    r.emit(&s, Event::ProcessTyped(typed));
    r.advance(3_000);
    let stopped = ProcessStopped {
        process: "p3".into(),
        by: StoppedBy::Person,
    };
    r.emit(&s, Event::ProcessStopped(stopped));
    r.step(&mut s, Purpose::Reply, None);
    r.reply(&mut s, text("Now the log."), StopReason::ToolUse, None);

    // Long output is cut, and the whole of it is kept.
    let input = args([("path", FOLDER.1), ("command", "cat build.log")]);
    let card = vec![item("Command", "cat build.log"), item("Folder", FOLDER.1)];
    let rule = ApprovalRule::ThreeFlag;
    ask(
        &mut r,
        &mut s,
        ("cal_0006", "run_command", input),
        card,
        rule,
        Decision::Allow,
    );
    let head = "step 1 of 400: compile\n".repeat(2);
    let out = format!(
        "Exit code 0.\nOutput:\n{head}[18640 bytes left out here. Read all of it with result_read cal_0006.]\nstep 400 of 400: link\n"
    );
    let facts = [
        ("path", Value::from(FOLDER.1)),
        ("exit_code", Value::from(0u64)),
        ("kept", Value::from("cal_0006")),
    ];
    done(&mut r, &mut s, "cal_0006", &out, meta(facts, &[]), 900);
    close(
        &mut r,
        &mut s,
        "The person stopped p3; the build ran all 400 steps.",
    );
    r.finish()
}

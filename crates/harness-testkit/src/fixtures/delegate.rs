// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! delegate-basic and delegate-child (revision 10): a parent on the
//! built-in `test` preset asks a helper where a port is set; the helper,
//! a delegated session on the built-in `delegate` preset, reads two files
//! and reports, and the parent answers from the report. The helper sees
//! only its task, never the person's words.

use super::build::*;
use super::script::*;
use crate::recorder::Recorder;
use harness_core::kits::agents::DELEGATE_PERSONA;
use harness_core::kits::kit_spec;
use harness_core::*;

/// The person's question, which no request of the helper holds.
pub const ASKED: &str = "Where is the port of the preview server set?";
const TASK: &str =
    "Find where the preview server's port is set in Design/config.toml or Design/notes.md.";
const REPORT: &str = "The port is 8443, set in Design/config.toml line 3 (preview.port). \
Design/notes.md does not mention a port.";
const FILES: [(&str, &str); 2] = [
    (
        "Design/notes.md",
        "Design/notes.md, lines 1 to 2 of 2.\nPreview colours are in palette.md.\nRun the preview before each review.\n",
    ),
    (
        "Design/config.toml",
        "Design/config.toml, lines 1 to 3 of 3.\n[preview]\nhost = \"localhost\"\nport = 8443\n",
    ),
];

fn spec(name: &str) -> ToolSpec {
    kit_spec(name).expect("a kit tool").tool_spec()
}

/// The helper's session, started when the parent's call is made.
fn child(id: SessionId, parent: ParentRef, at: Millis) -> (Vec<SessionEvent>, Millis) {
    let mut r = Recorder::new();
    r.advance(at - r.now());
    let mut start = interactive_start("chat", "delegate", Profile::Standard);
    start.class = SessionClass::Delegated;
    start.depth = 1;
    start.parent = Some(parent);
    start.model = Some(MODEL.into());
    let s = r.session_as(id, start, MODEL);
    let mut x = Script {
        r,
        s,
        turn_at: at,
        turn_usage: Usage::default(),
        steps: 0,
    };
    x.r.preset_prompt(&mut x.s, DELEGATE_PERSONA);
    x.r.turn(&mut x.s, Cause::Delegate, None);
    x.r.user(&mut x.s, TASK);
    let read = spec("read_file");
    for (n, (path, body)) in FILES.iter().enumerate() {
        let offered = (n == 0).then(|| vec![read.clone()]);
        let began = x.step(offered, true);
        let used = usage(320 + 60 * n as u64, 14);
        x.reply(began, "", StopReason::ToolUse, used);
        let id = format!("cal_000{}", n + 1);
        let input = Value::object([("path", Value::from(*path))]);
        x.r.call(&mut x.s, call(&id, &read, input, None));
        x.r.result(&mut x.s, result(&id, ToolOutcome::Ok, text(body)), 4);
        x.end_step(began, StepOutcome::ToolCalls, Some(used));
    }
    let began = x.step(None, true);
    x.answer(began, REPORT, usage(470, 30));
    x.end_turn();
    let end = x.r.now();
    (x.r.finish(), end)
}

/// Both sessions: the parent's events, then the helper's.
pub fn record() -> (Vec<SessionEvent>, Vec<SessionEvent>) {
    let mut x = Script::on_test(Profile::Standard);
    let helper = SessionId::new(x.r.id("ses"));
    x.ask(ASKED);
    let delegate = spec("delegate_task");
    let began = x.step(Some(vec![delegate.clone()]), true);
    let used = usage(240, 40);
    x.reply(began, "", StopReason::ToolUse, used);
    let input = Value::object([
        ("task", Value::from(TASK)),
        ("title", Value::from("Find the preview port")),
    ]);
    let mut ask = call("cal_0001", &delegate, input, None);
    ask.child = Some(helper.clone());
    x.r.call(&mut x.s, ask);
    let parent = ParentRef {
        session: x.s.session.clone(),
        call: CallId::from("cal_0001"),
    };
    let (helper_events, end) = child(helper.clone(), parent, x.r.now());
    let lines = format!(
        "The helper finished.\nThis is the helper's own account; check anything that matters.\n{REPORT}"
    );
    let mut done = result("cal_0001", ToolOutcome::Ok, text(&lines));
    let spent = Value::object([
        ("input_tokens", Value::from(1150u64)),
        ("output_tokens", Value::from(58u64)),
    ]);
    done.meta = Some(Value::object([
        ("child", Value::from(helper.as_str())),
        ("steps", Value::from(3u64)),
        ("usage", spent),
        ("stop", Value::from("done")),
        ("needed_person", Value::from(0u64)),
    ]));
    let ms = end - x.r.now();
    x.r.result(&mut x.s, done, ms);
    x.end_step(began, StepOutcome::ToolCalls, Some(used));
    let began = x.step(None, true);
    let said = "It is set in Design/config.toml, line 3: port = 8443.";
    x.answer(began, said, usage(330, 16));
    x.end_turn();
    x.r.emit_title(&mut x.s, "Preview server port", TitleSource::Heuristic);
    (x.r.finish(), helper_events)
}

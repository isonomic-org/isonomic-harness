// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! files-attachment: a 10,000-byte attachment read on demand. No folder
//! is linked; the person's message carries `report.txt`, which the
//! request names in the session's `Attachments` folder instead of holding
//! its text, and the model reads it in two pages.

use super::build::*;
use super::kits_files::spec;
use crate::recorder::{Ctx, Recorder};
use harness_core::*;

/// The report: 200 lines of 49 characters and a newline.
pub fn report() -> String {
    (1..=200)
        .map(|n| format!("Line {n:03} of the report {}\n", "-".repeat(26)))
        .collect()
}

/// The result cap the session's tools were given.
pub const CAP: usize = 8 * 1024;

fn read(r: &mut Recorder, s: &mut Ctx, id: &str, input: Value, out: &str, lines: [u64; 2]) {
    let meta = Value::object([
        (
            "scope",
            Value::from(format!("attachments:{}", s.session).as_str()),
        ),
        ("backend", Value::from("host")),
        ("path", Value::from("Attachments/report.txt")),
        ("version", Value::from("m1")),
        ("first", Value::from(lines[0])),
        ("last", Value::from(lines[1])),
        ("total", Value::from(200u64)),
    ]);
    r.call(s, call(id, &spec("read_file"), input, None));
    let done = ToolResult {
        meta: Some(meta),
        ..result(id, ToolOutcome::Ok, text(out))
    };
    r.result(s, done, 30);
}

/// The fixture's events.
pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "chat", Profile::Standard);
    let body = report();
    let lines: Vec<&str> = body.split_inclusive('\n').collect();
    r.turn(&mut s, Cause::User, None);
    r.user_blocks(
        &mut s,
        vec![
            Block::text("What does the report say about cost?"),
            Block::Attachment(Attachment {
                blob: BlobId::from("blb_0001"),
                name: "report.txt".into(),
                media_type: "text/plain".into(),
                bytes: 10_000,
                text: Some(body.clone()),
                width: None,
                height: None,
            }),
        ],
    );
    r.context_with(&mut s, None, Vec::new());
    let reads = ["list_dir", "read_file", "search_files"].map(spec).to_vec();
    r.step(&mut s, Purpose::Reply, Some(reads));
    r.reply(&mut s, text("Let me read it."), StopReason::ToolUse, None);
    let first = format!(
        "Attachments/report.txt, lines 1 to 162 of 200. Go on with from_line = 163.\n{}",
        lines[..162].concat()
    );
    let path = Value::object([("path", Value::from("Attachments/report.txt"))]);
    read(&mut r, &mut s, "cal_0001", path, &first, [1, 162]);
    r.end_step(&mut s, StepOutcome::ToolCalls);
    r.step(&mut s, Purpose::Reply, None);
    r.reply(&mut s, text("There is more."), StopReason::ToolUse, None);
    let rest = format!(
        "Attachments/report.txt, lines 163 to 200 of 200.\n{}",
        lines[162..].concat()
    );
    let next = Value::object([
        ("path", Value::from("Attachments/report.txt")),
        ("from_line", Value::from(163u64)),
    ]);
    read(&mut r, &mut s, "cal_0002", next, &rest, [163, 200]);
    r.end_step(&mut s, StepOutcome::ToolCalls);
    r.step(&mut s, Purpose::Reply, None);
    let answer = "The report is 200 numbered lines; none of them names a cost.";
    r.reply(&mut s, text(answer), StopReason::End, None);
    r.end_step(&mut s, StepOutcome::Complete);
    r.end_turn(&mut s, TurnStop::Done, None);
    r.finish()
}

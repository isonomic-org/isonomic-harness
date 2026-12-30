// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! documents-artifact: a session with the documents kit and no folder
//! writes a titled document, then a second version of it; the person then
//! rates the last reply. The store's blobs are not needed to rebuild a
//! request: the calls' inputs are the record.

use super::build::*;
use crate::recorder::Recorder;
use crate::tools;
use harness_core::kits::kit_spec;
use harness_core::*;

/// The fixture's events.
pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "chat", Profile::Standard);
    r.preset_prompt(&mut s, super::chat_basic::PROMPT);
    let write = kit_spec("artifact_write").expect("a kit tool").tool_spec();
    let mut offered = tools::toolkit();
    offered.push(write.clone());
    let turns = [
        (
            "Write a plan with one heading, A.",
            "# A",
            None,
            1,
            ArtifactOp::Create,
        ),
        (
            "Make the heading B.",
            "# B",
            Some("art_0001"),
            2,
            ArtifactOp::Update,
        ),
    ];
    let mut last = 0;
    for (n, (asked, body, artifact, version, op)) in turns.into_iter().enumerate() {
        r.turn(&mut s, Cause::User, None);
        r.user(&mut s, asked);
        r.context(&mut s, None);
        r.step(&mut s, Purpose::Reply, (n == 0).then(|| offered.clone()));
        r.reply(&mut s, text(""), StopReason::ToolUse, None);
        let id = format!("cal_{:04}", n + 1);
        let mut input = vec![
            ("title", Value::from("Plan")),
            ("kind", Value::from("markdown")),
            ("text", Value::from(body)),
        ];
        if let Some(a) = artifact {
            input.push(("artifact", Value::from(a)));
        }
        r.call(&mut s, call(&id, &write, Value::object(input), None));
        r.advance(40);
        r.emit(
            &s,
            Event::Artifact(ArtifactEvent {
                artifact: ArtifactId::from("art_0001"),
                version,
                op,
                title: "Plan".into(),
                media_type: "text/markdown".into(),
                blob: BlobId::new(format!("blb_{version:04}")),
                bytes: body.len() as u64,
                call: Some(CallId::new(id.clone())),
            }),
        );
        let saved = format!("Saved art_0001 version {version} (3 bytes)");
        r.result(&mut s, result(&id, ToolOutcome::Ok, text(&saved)), 20);
        r.end_step(&mut s, StepOutcome::ToolCalls);
        r.step(&mut s, Purpose::Reply, None);
        let said = format!("The plan is saved as version {version}.");
        last = r.reply(&mut s, text(&said), StopReason::End, None);
        r.end_step(&mut s, StepOutcome::Complete);
        r.end_turn(&mut s, TurnStop::Done, None);
    }
    r.advance(5_000);
    s.turn = None;
    s.step = None;
    let liked = Feedback {
        message: Some(last),
        rating: Some(Rating::Positive),
        note: None,
        category: None,
    };
    r.emit(&s, Event::Feedback(liked));
    r.finish()
}

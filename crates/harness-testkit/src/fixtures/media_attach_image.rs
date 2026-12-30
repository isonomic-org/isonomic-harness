// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! media-attach-image: the person sends a 2 MiB picture with the text the
//! window recognised in it. The model takes no pictures, so the request
//! holds the picture's one line and no pixels.

use super::build::*;
use crate::recorder::Recorder;
use crate::tools;
use harness_core::*;

/// The fixture's events.
pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "chat", Profile::Standard);
    r.preset_prompt(&mut s, super::chat_basic::PROMPT);
    r.turn(&mut s, Cause::User, None);
    r.user_blocks(
        &mut s,
        vec![
            Block::text("What is the total?"),
            Block::Attachment(Attachment {
                blob: BlobId::from("blb_0001"),
                name: "receipt.png".into(),
                media_type: "image/png".into(),
                bytes: 2_097_152,
                text: Some("TOTAL 42.10".into()),
                width: Some(1200),
                height: Some(1600),
            }),
        ],
    );
    r.context(&mut s, None);
    r.step(&mut s, Purpose::Reply, Some(tools::toolkit()));
    r.reply(&mut s, text("The total is 42.10."), StopReason::End, None);
    r.end_step(&mut s, StepOutcome::Complete);
    r.end_turn(&mut s, TurnStop::Done, None);
    r.finish()
}

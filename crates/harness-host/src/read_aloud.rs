// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read aloud (KIT-16): the speech text of one reply and where a voice
//! cuts it, for the window to play. It writes nothing to the log.

use crate::exec::lock;
use crate::host::Host;
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::speech_text::TextRange;
use harness_core::speech_text::{segments, speech_estimate_ms, speech_text, SegmentRule};
use harness_core::*;

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// What a reply sounds like.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadAloud {
    /// The text a voice reads.
    pub text: String,
    /// Its segments, in order; they cover `text` without gap or overlap.
    pub segments: Vec<TextRange>,
    /// How long reading it all takes, in ms.
    pub estimate_ms: u64,
}

impl Host {
    /// The speech text of one assistant message of the session and its
    /// segments. Writes nothing. The owner only. A `seq` that is not an
    /// assistant message of the session is `NotFound`.
    pub fn read_aloud_plan(
        &self,
        caller: &Caller,
        session: &SessionId,
        message: Seq,
    ) -> Fut<'_, ReadAloud> {
        let (me, caller, session) = (self.0.clone(), caller.clone(), session.clone());
        Box::pin(async move {
            let slot = me.owned(&caller, &session).await?;
            let markdown = {
                let lp = lock(&slot.lp);
                let reply = lp.events().iter().find_map(|e| match &e.event {
                    Event::Assistant(a) if e.session == slot.id && e.seq == message => {
                        Some(a.content.clone())
                    }
                    _ => None,
                });
                let content = reply.ok_or(HostError::NotFound)?;
                let texts = content.iter().filter_map(|b| match b {
                    Block::Text { text } => Some(text.as_str()),
                    _ => None,
                });
                texts.collect::<Vec<_>>().join("\n\n")
            };
            let text = speech_text(&markdown);
            Ok(ReadAloud {
                segments: segments(&text, &SegmentRule::default()),
                estimate_ms: speech_estimate_ms(&text),
                text,
            })
        })
    }
}

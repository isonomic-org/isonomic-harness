// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A speaker for tests: each utterance starts at once and, unless held,
//! plays to its end at once; `stop` ends what is still playing.

use super::{SpeakSpec, Speaker, Spoken, SpokenEnd, Voice};
use crate::feed::{lock, Feed, Last};
use crate::{SenseError, SenseResult};
use harness_core::future::{ready, BoxFuture, BoxStream, Stream};
use harness_core::senses::errors;
use harness_core::speech_text::speech_estimate_ms;
use harness_core::SessionId;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

/// How many utterances of one session may be queued or playing.
const QUEUE_MAX: usize = 3;

impl Last for Spoken {
    fn last(&self) -> bool {
        matches!(self, Spoken::Ended(_))
    }
}

/// A speaker for tests.
#[derive(Default)]
pub struct ScriptedSpeaker {
    voices: Vec<Voice>,
    held: bool,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    calls: Vec<&'static str>,
    spoken: Vec<SpeakSpec>,
    playing: Vec<(SessionId, Arc<Feed<Spoken>>)>,
}

/// One utterance's stream; dropping it leaves the sound playing.
struct Playing(Arc<Feed<Spoken>>);

impl Stream for Playing {
    type Item = Spoken;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Spoken>> {
        self.0.poll(cx).map(|item| item.map(|(item, _)| item))
    }
}

/// A voice with this id, named after it, speaking English.
pub fn voice(id: &str) -> Voice {
    Voice {
        id: id.into(),
        name: id.into(),
        language: "en".into(),
    }
}

impl ScriptedSpeaker {
    /// A speaker with these voices; each utterance plays to its end.
    pub fn new(voices: Vec<Voice>) -> Self {
        ScriptedSpeaker {
            voices,
            ..Self::default()
        }
    }

    /// Each utterance keeps playing until `stop` or [`finish`](Self::finish).
    pub fn held(mut self) -> Self {
        self.held = true;
        self
    }

    /// Play every held utterance to its end.
    pub fn finish(&self) {
        let playing = std::mem::take(&mut lock(&self.inner).playing);
        for (_, feed) in playing {
            feed.push([Spoken::Remaining { ms: 0 }, Spoken::Ended(SpokenEnd::Done)]);
        }
    }

    /// What was asked to be said, in order.
    pub fn spoken(&self) -> Vec<SpeakSpec> {
        lock(&self.inner).spoken.clone()
    }

    /// The calls made, by name (`voices`, `speak`, `stop`, `busy`,
    /// `forget`), in order.
    pub fn calls(&self) -> Vec<&'static str> {
        lock(&self.inner).calls.clone()
    }

    fn stop_where(&self, which: impl Fn(&SessionId) -> bool) {
        let mut inner = lock(&self.inner);
        inner.playing.retain(|(s, feed)| {
            if which(s) {
                feed.cut(Spoken::Ended(SpokenEnd::Stopped));
            }
            !which(s) && !feed.ended()
        });
    }
}

impl Speaker for ScriptedSpeaker {
    fn voices(&self) -> BoxFuture<'_, Vec<Voice>> {
        lock(&self.inner).calls.push("voices");
        ready(self.voices.clone())
    }

    fn speak<'a>(
        &'a self,
        spec: &'a SpeakSpec,
    ) -> BoxFuture<'a, SenseResult<BoxStream<'static, Spoken>>> {
        let mut inner = lock(&self.inner);
        inner.calls.push("speak");
        if let Err(e) = super::validate(spec.clone(), &self.voices) {
            return ready(Err(e));
        }
        inner.playing.retain(|(_, f)| !f.ended());
        let queued = inner.playing.iter().filter(|(s, _)| *s == spec.session);
        if queued.count() >= QUEUE_MAX {
            let why = "Three things are already being said. Try again when one is done.";
            return ready(Err(SenseError::new(errors::SPEECH_BUSY, why)));
        }
        inner.spoken.push(spec.clone());
        let feed = Arc::new(Feed::default());
        let ms = u32::try_from(speech_estimate_ms(&spec.text)).unwrap_or(u32::MAX);
        feed.push([Spoken::Started, Spoken::Remaining { ms }]);
        if self.held {
            inner.playing.push((spec.session.clone(), feed.clone()));
        } else {
            feed.push([
                Spoken::Remaining { ms: ms / 2 },
                Spoken::Remaining { ms: 0 },
                Spoken::Ended(SpokenEnd::Done),
            ]);
        }
        ready(Ok(Box::pin(Playing(feed)) as BoxStream<'static, Spoken>))
    }

    fn stop<'a>(&'a self, session: &'a SessionId) -> BoxFuture<'a, ()> {
        lock(&self.inner).calls.push("stop");
        self.stop_where(|s| s == session);
        ready(())
    }

    fn busy(&self) -> BoxFuture<'_, Option<SessionId>> {
        let mut inner = lock(&self.inner);
        inner.calls.push("busy");
        let now = inner.playing.iter().find(|(_, f)| !f.ended());
        ready(now.map(|(s, _)| s.clone()))
    }

    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        lock(&self.inner).calls.push("forget");
        self.stop_where(|s| sessions.contains(s));
        ready(())
    }
}

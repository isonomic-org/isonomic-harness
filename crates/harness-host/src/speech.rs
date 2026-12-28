// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Speech for the person: a reply read aloud on the speech kit's speaker,
//! segment by segment, the voice they chose, and the files `audio_transcribe`
//! may read. Reading writes no event, sets no flag and makes no audit
//! record.

use crate::host::{Host, Inner, Slot};
use crate::types::*;
use harness_core::access::{Access, PreviewItem};
use harness_core::future::{next, BoxFuture, BoxStream};
use harness_core::senses::errors;
use harness_core::*;
use harness_senses::speech::{AudioFile, AudioFiles, SpeakSpec, Speaker, SpeechKit, Spoken};
use harness_senses::speech::{SpokenEnd, Voice};
use harness_toolkit::files::{resolve, FileSystem};
use harness_tools::{ToolCtx, ToolDone};
use std::sync::Arc;

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// Sound left to play below which the next segment is queued, in ms.
const AHEAD_MS: u32 = 15_000;

/// Where a reading is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadPhase {
    /// The first sound began.
    Reading,
    /// The last segment was played to its end.
    Done,
    /// It was stopped, failed, or a capture, an archive or a purge ended it.
    Stopped,
}

/// Live news of a reading (lossy, on the deltas' queue; never stored).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpeechUpdate {
    /// The assistant message read.
    pub message: Seq,
    /// Where it is.
    pub phase: ReadPhase,
}

/// The files `audio_transcribe` may read: a path in a folder linked for
/// the call's app, found by the files kit's service, and readable by its
/// rules (nothing inside version-control metadata).
pub struct FolderAudio(Arc<dyn FileSystem>);

impl FolderAudio {
    /// Over the files kit's service.
    pub fn new(fs: Arc<dyn FileSystem>) -> Arc<Self> {
        Arc::new(FolderAudio(fs))
    }
}

impl AudioFiles for FolderAudio {
    fn resolve<'a>(
        &'a self,
        cx: &'a ToolCtx,
        path: &'a str,
    ) -> BoxFuture<'a, Result<(AudioFile, Access), ToolDone>> {
        Box::pin(async move {
            let failed = |code: &str, m: &str| ToolDone::error(code, m);
            let at = resolve(&cx.app, &self.0.linked(&cx.app), path.trim())
                .and_then(|at| at.readable().map(|()| at))
                .map_err(|e| failed(e.code, &e.message))?;
            let found = self
                .0
                .stat(&at)
                .await
                .map_err(|e| failed(e.code, &e.message))?;
            if !found.is_some_and(|e| !e.dir) {
                let m = format!("{} is not a file in a linked folder.", at.logical());
                return Err(failed(harness_core::kits::files_errors::NOT_FOUND, &m));
            }
            let access = Access {
                sensitive: false,
                scope: at.scope(),
                preview: vec![PreviewItem::new("File", &at.logical())],
                reversible: true,
                remember: Remember::Session,
                confined: false,
                effects: None,
                also: Vec::new(),
                adds: Vec::new(),
            };
            let file = AudioFile {
                path: at.logical(),
                name: at.name().to_string(),
            };
            Ok((file, access))
        })
    }
}

/// The files over the files kit's service, when there is one.
pub(crate) fn audio_files(fs: Option<Arc<dyn FileSystem>>) -> Arc<dyn AudioFiles> {
    match fs {
        Some(fs) => FolderAudio::new(fs),
        None => Arc::new(Unlinked),
    }
}

/// No folder is linked.
struct Unlinked;

impl AudioFiles for Unlinked {
    fn resolve<'a>(
        &'a self,
        _: &'a ToolCtx,
        _: &'a str,
    ) -> BoxFuture<'a, Result<(AudioFile, Access), ToolDone>> {
        let code = harness_core::kits::files_errors::NOT_LINKED;
        harness_core::future::ready(Err(ToolDone::error(code, "No folder is linked.")))
    }
}

fn sense(code: &str, message: &str) -> HostError {
    HostError::Sense(code.into(), message.into())
}

impl Inner {
    /// The speech kit among the kits.
    pub(crate) fn speech(&self) -> Option<&SpeechKit> {
        self.kits
            .iter()
            .find_map(|k| k.as_any()?.downcast_ref::<SpeechKit>())
    }

    /// What speaks, or why nothing does.
    fn speaker(&self) -> Result<Arc<dyn Speaker>, HostError> {
        let kit = self.speech().and_then(SpeechKit::speaking);
        kit.cloned()
            .ok_or_else(|| sense(errors::SENSES_UNAVAILABLE, "Nothing can speak here."))
    }

    /// Stop whatever is said aloud, before a capture listens.
    pub(crate) async fn hush(&self) {
        let Ok(speaker) = self.speaker() else {
            return;
        };
        if let Some(session) = speaker.busy().await {
            speaker.stop(&session).await;
        }
    }
}

impl Host {
    /// Read an assistant message of the session aloud, in the voice the
    /// session's app chose. Stops any other reading first. The owner
    /// only. Nothing is written to the log.
    pub fn read_aloud(&self, caller: &Caller, session: &SessionId, message: Seq) -> Fut<'_, ()> {
        let (caller, session) = (caller.clone(), session.clone());
        Box::pin(async move {
            let me = &self.0;
            let slot = me.owned(&caller, &session).await?;
            let speaker = me.speaker()?;
            if me.senses.as_ref().is_some_and(|s| s.hearing()) {
                let why = "The microphone is listening, so nothing is read aloud now.";
                return Err(sense(errors::SPEECH_CAPTURING, why));
            }
            let plan = self.read_aloud_plan(&caller, &session, message).await?;
            let parts: Vec<String> = plan
                .segments
                .iter()
                .map(|r| plan.text[r.start..r.end].to_string())
                .collect();
            if parts.is_empty() {
                return Err(sense(
                    errors::SPEECH_EMPTY,
                    "There is nothing to read aloud.",
                ));
            }
            me.hush().await;
            let (voice, rate) = me
                .speech()
                .map(|k| k.voice(&slot.app))
                .unwrap_or((None, 100));
            let reading = Reading {
                slot,
                speaker,
                message,
                parts,
                voice,
                rate,
            };
            me.deps.spawner.spawn(Box::pin(reading.run()));
            Ok(())
        })
    }

    /// Stop what the session says aloud. The owner only.
    pub fn stop_reading(&self, caller: &Caller, session: &SessionId) -> Fut<'_, ()> {
        let (caller, session) = (caller.clone(), session.clone());
        Box::pin(async move {
            self.0.owned(&caller, &session).await?;
            self.0.speaker()?.stop(&session).await;
            Ok(())
        })
    }

    /// The installed voices; the first is the default. None without a
    /// speaker.
    pub fn voices(&self) -> BoxFuture<'_, Vec<Voice>> {
        Box::pin(async move {
            match self.0.speaker() {
                Ok(s) => s.voices().await,
                Err(_) => Vec::new(),
            }
        })
    }

    /// The voice and rate (percent, 50 to 200) the calling app's speech is
    /// said in. An app chooses only its own; `None` is the default voice.
    pub fn set_voice(&self, caller: &Caller, voice: Option<String>, rate: u8) -> Fut<'_, ()> {
        let caller = caller.clone();
        Box::pin(async move {
            let Scope::App { app, .. } = &caller.scope else {
                return Err(HostError::Unauthorized);
            };
            let speaker = self.0.speaker()?;
            let voices = speaker.voices().await;
            if voice
                .as_ref()
                .is_some_and(|v| !voices.iter().any(|x| &x.id == v))
            {
                return Err(HostError::InvalidInput(
                    "No such voice is installed.".into(),
                ));
            }
            let kit = self.0.speech().expect("a speaker is the speech kit's");
            kit.set_voice(app, voice, rate.clamp(50, 200));
            Ok(())
        })
    }
}

/// One reading: its segments, said one after another.
struct Reading {
    slot: Arc<Slot>,
    speaker: Arc<dyn Speaker>,
    message: Seq,
    parts: Vec<String>,
    voice: Option<String>,
    rate: u8,
}

impl Reading {
    fn publish(&self, phase: ReadPhase) {
        let message = self.message;
        self.slot.hub.speech(SpeechUpdate { message, phase });
    }

    async fn say(&self, n: usize) -> Option<BoxStream<'static, Spoken>> {
        let spec = SpeakSpec {
            session: self.slot.id.clone(),
            utterance: format!("read-{}-{n}", self.message),
            text: self.parts[n].clone(),
            voice: self.voice.clone(),
            rate: self.rate,
        };
        self.speaker.speak(&spec).await.ok()
    }

    async fn run(self) {
        let phase = self.play().await;
        if phase == ReadPhase::Stopped {
            self.speaker.stop(&self.slot.id).await;
        }
        self.publish(phase);
    }

    /// Play every segment; how it ended.
    async fn play(&self) -> ReadPhase {
        let Some(mut now) = self.say(0).await else {
            return ReadPhase::Stopped;
        };
        let (mut n, mut ahead, mut started) = (0, None, false);
        loop {
            match next(&mut now).await {
                Some(Spoken::Started) if !started => {
                    started = true;
                    self.publish(ReadPhase::Reading);
                }
                Some(Spoken::Remaining { ms }) if ms <= AHEAD_MS && ahead.is_none() => {
                    if n + 1 < self.parts.len() {
                        ahead = Some(self.say(n + 1).await);
                    }
                }
                Some(Spoken::Ended(SpokenEnd::Done)) => {
                    n += 1;
                    if n == self.parts.len() {
                        return ReadPhase::Done;
                    }
                    let queued = match ahead.take() {
                        Some(queued) => queued,
                        None => self.say(n).await,
                    };
                    let Some(queued) = queued else {
                        return ReadPhase::Stopped;
                    };
                    now = queued;
                }
                Some(Spoken::Ended(_)) | None => return ReadPhase::Stopped,
                Some(_) => {}
            }
        }
    }
}

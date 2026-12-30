// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What says text aloud on this machine, and the checks on one utterance
//! before it is queued.

use crate::{SenseError, SenseResult};
use harness_core::future::{BoxFuture, BoxStream};
use harness_core::senses::errors;
use harness_core::SessionId;

/// The most characters in one utterance.
pub const SPEAK_MAX: usize = 2_000;

/// The slowest and the fastest rate, in percent.
const RATES: (u8, u8) = (50, 200);

/// An installed voice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Voice {
    /// Its id.
    pub id: String,
    /// Its name, for the person.
    pub name: String,
    /// The language it speaks.
    pub language: String,
}

/// One thing to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpeakSpec {
    /// The session that speaks.
    pub session: SessionId,
    /// The caller's name for this utterance, unique in the session.
    pub utterance: String,
    /// Plain text, 1 to 2,000 characters.
    pub text: String,
    /// A voice id; `None` is the first of `voices()`.
    pub voice: Option<String>,
    /// Speed in percent, 50 to 200. Default 100.
    pub rate: u8,
}

/// How an utterance ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpokenEnd {
    /// All of it was played.
    Done,
    /// It was stopped.
    Stopped,
    /// It failed, with this code.
    Failed(&'static str),
}

/// One item of an utterance's stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Spoken {
    /// Sound began.
    Started,
    /// Sound made and not yet played. At most 4 a second.
    Remaining {
        /// How much, in milliseconds.
        ms: u32,
    },
    /// Exactly one, last.
    Ended(SpokenEnd),
}

/// Says text aloud on this machine. The engine implements it over the
/// speech worker and the helper's player; [`super::ScriptedSpeaker`] is
/// the fake. No method mutes or changes the volume, and no text goes to
/// another device.
pub trait Speaker: Send + Sync {
    /// The installed voices; the first is the default.
    fn voices(&self) -> BoxFuture<'_, Vec<Voice>>;

    /// Queue an utterance. Resolves when it is queued. One plays at a
    /// time; a session may have 3 queued or playing (`speech.busy`). A
    /// voice it does not have is `speech.no_voice`. Dropping the stream
    /// does not stop the sound.
    fn speak<'a>(
        &'a self,
        spec: &'a SpeakSpec,
    ) -> BoxFuture<'a, SenseResult<BoxStream<'static, Spoken>>>;

    /// Stop the session's sound within 200 ms and clear its queue.
    fn stop<'a>(&'a self, session: &'a SessionId) -> BoxFuture<'a, ()>;

    /// The session that is speaking.
    fn busy(&self) -> BoxFuture<'_, Option<SessionId>>;

    /// These sessions ended: stop theirs.
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()>;
}

/// The spec with the rate clamped, or why it cannot be said: over
/// [`SPEAK_MAX`] characters, no letter or digit, or no such voice.
pub fn validate(mut spec: SpeakSpec, voices: &[Voice]) -> SenseResult<SpeakSpec> {
    if spec.text.chars().count() > SPEAK_MAX {
        let why = "That is more than 2,000 characters to say at once.";
        return Err(SenseError::new(errors::SPEECH_TOO_LONG, why));
    }
    if !spec.text.chars().any(char::is_alphanumeric) {
        return Err(SenseError::new(
            errors::SPEECH_EMPTY,
            "There is nothing to say.",
        ));
    }
    let known = match &spec.voice {
        Some(id) => voices.iter().any(|v| &v.id == id),
        None => !voices.is_empty(),
    };
    if !known {
        let why = "No voice is installed for speaking. Choose one in Settings.";
        return Err(SenseError::new(errors::SPEECH_NO_VOICE, why));
    }
    spec.rate = spec.rate.clamp(RATES.0, RATES.1);
    Ok(spec)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(text: &str, voice: Option<&str>, rate: u8) -> SpeakSpec {
        SpeakSpec {
            session: SessionId::from("ses_a"),
            utterance: "u1".into(),
            text: text.into(),
            voice: voice.map(String::from),
            rate,
        }
    }

    // T-AUD-30-2
    #[test]
    fn speak_spec_is_validated() {
        let voices = [Voice {
            id: "v1".into(),
            name: "One".into(),
            language: "en".into(),
        }];
        let code = |s| validate(s, &voices).unwrap_err().code;
        assert_eq!(
            code(spec(&"a".repeat(2_001), None, 100)),
            errors::SPEECH_TOO_LONG
        );
        assert_eq!(code(spec("...", None, 100)), errors::SPEECH_EMPTY);
        assert_eq!(code(spec("Hi.", Some("x9"), 100)), errors::SPEECH_NO_VOICE);
        assert_eq!(
            validate(spec("Hi.", None, 100), &[]).unwrap_err().code,
            errors::SPEECH_NO_VOICE
        );
        assert_eq!(
            validate(spec("Hi.", Some("v1"), 255), &voices)
                .unwrap()
                .rate,
            200
        );
        assert_eq!(validate(spec("Hi.", None, 10), &voices).unwrap().rate, 50);
        assert!(validate(spec(&"a".repeat(2_000), None, 100), &voices).is_ok());
    }
}

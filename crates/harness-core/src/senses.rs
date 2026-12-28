// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the senses share with the log: the error codes a capture, speech
//! recognition or typing into another app can end with.

/// Error codes of the senses.
pub mod errors {
    /// The operating system has not given a permission; the message names
    /// it.
    pub const SENSES_NOT_PERMITTED: &str = "senses.not_permitted";
    /// The part that reaches the device is not there, or stopped.
    pub const SENSES_UNAVAILABLE: &str = "senses.unavailable";
    /// This version of the operating system cannot do it.
    pub const SENSES_UNSUPPORTED: &str = "senses.unsupported";
    /// The screen did not answer within the host's deadline.
    pub const SENSES_TIMEOUT: &str = "senses.timeout";
    /// Another capture holds the microphone or the computer's sound.
    pub const CAPTURE_BUSY: &str = "capture.busy";
    /// Only a session a person takes part in may capture.
    pub const CAPTURE_CLASS: &str = "capture.class";
    /// The caller may not start or end a capture of this session.
    pub const CAPTURE_CALLER: &str = "capture.caller";
    /// The session's preset does not allow this kind of capture, or its
    /// kind and sources do not go together.
    pub const CAPTURE_PRESET: &str = "capture.preset";
    /// No permission covers a source, or typing.
    pub const CAPTURE_NOT_GRANTED: &str = "capture.not_granted";
    /// No such capture is running.
    pub const CAPTURE_UNKNOWN: &str = "capture.unknown";
    /// The capture was running when the engine stopped.
    pub const CAPTURE_INTERRUPTED: &str = "capture.interrupted";
    /// The spec of a capture is not valid; the message names the field.
    pub const CAPTURE_SPEC: &str = "capture.spec";
    /// The call does not fit the capture's kind or state.
    pub const CAPTURE_STATE: &str = "capture.state";
    /// A finish was asked while the capture still listens.
    pub const CAPTURE_RUNNING: &str = "capture.running";
    /// The text a capture's turn would read is over the limit.
    pub const CAPTURE_TOO_LONG: &str = "capture.too_long";
    /// No input device, or the microphone failed after five rebuilds.
    pub const AUDIO_NO_INPUT: &str = "audio.no_input";
    /// The file is not sound that can be read, or is over four hours.
    pub const AUDIO_FORMAT: &str = "audio.format";
    /// The speech model is not installed.
    pub const SPEECH_NO_MODEL: &str = "speech.no_model";
    /// There is not enough memory for the speech model.
    pub const SPEECH_MEMORY: &str = "speech.memory";
    /// The speech model failed.
    pub const SPEECH_FAILED: &str = "speech.failed";
    /// Four transcriptions already wait, or three utterances are queued.
    pub const SPEECH_BUSY: &str = "speech.busy";
    /// A transcription took longer than its deadline.
    pub const SPEECH_TIMEOUT: &str = "speech.timeout";
    /// No voice is installed, or the chosen one is gone.
    pub const SPEECH_NO_VOICE: &str = "speech.no_voice";
    /// The text to say is over 2,000 characters.
    pub const SPEECH_TOO_LONG: &str = "speech.too_long";
    /// Nothing to say: no letter or digit is left.
    pub const SPEECH_EMPTY: &str = "speech.empty";
    /// A capture holds the microphone: it would hear what is said.
    pub const SPEECH_CAPTURING: &str = "speech.capturing";
    /// A password field has the keyboard.
    pub const TYPING_SECURE_FIELD: &str = "typing.secure_field";
    /// The app in front takes no typed text: a security prompt, the
    /// system's settings, a password manager.
    pub const TYPING_PROTECTED_APP: &str = "typing.protected_app";
    /// Nothing in front takes text.
    pub const TYPING_NO_FIELD: &str = "typing.no_field";
    /// Another app or field is in front than when the person finished.
    pub const TYPING_MOVED: &str = "typing.moved";
    /// The text holds a line break or a control character, and the app in
    /// front is a code editor or runs commands.
    pub const TYPING_LINE_BREAK: &str = "typing.line_break";
    /// Every way to put the text there failed, and none of it is there.
    pub const TYPING_FAILED: &str = "typing.failed";
    /// Some of the text may be there. Never try again by itself: the text
    /// could be there twice.
    pub const TYPING_UNFINISHED: &str = "typing.unfinished";
    /// The sink already inserts for another capture and its queue of 4 is
    /// full.
    pub const TYPING_BUSY: &str = "typing.busy";
    /// A key chord with no modifier.
    pub const KEY_PLAIN: &str = "key.plain";
    /// A key chord the system or every app keeps for itself.
    pub const KEY_RESERVED: &str = "key.reserved";
    /// More than three keys in a chord.
    pub const KEY_TOO_MANY: &str = "key.too_many";
    /// Two bindings are equal, or one modifier-only binding is a prefix of
    /// another.
    pub const KEY_CONFLICT: &str = "key.conflict";
    /// A key name the parser does not know.
    pub const KEY_UNKNOWN: &str = "key.unknown";
    /// A dictation's replacements break a limit.
    pub const CAPTURE_REPLACEMENTS: &str = "capture.replacements";
    /// Too many style overrides, or a style this build does not know.
    pub const CAPTURE_STYLES: &str = "capture.styles";
    /// A dictation's fillers or languages break a limit.
    pub const CAPTURE_OPTIONS: &str = "capture.options";
    /// A dictation is too old to be inserted again.
    pub const CAPTURE_TOO_OLD: &str = "capture.too_old";
    /// A dictation was cancelled, revoked, failed or removed.
    pub const CAPTURE_CANCELLED: &str = "capture.cancelled";
    /// A dictation has no text.
    pub const CAPTURE_NOTHING: &str = "capture.nothing";
    /// The text cannot be removed now: the store cannot rewrite, or the
    /// session is in a turn or a capture.
    pub const CAPTURE_NO_REDACT: &str = "capture.no_redact";

    /// Every code above, in the order they are listed.
    pub const ALL: &[&str] = &[
        SENSES_NOT_PERMITTED,
        SENSES_UNAVAILABLE,
        SENSES_UNSUPPORTED,
        SENSES_TIMEOUT,
        CAPTURE_BUSY,
        CAPTURE_CLASS,
        CAPTURE_CALLER,
        CAPTURE_PRESET,
        CAPTURE_NOT_GRANTED,
        CAPTURE_UNKNOWN,
        CAPTURE_INTERRUPTED,
        CAPTURE_SPEC,
        CAPTURE_STATE,
        CAPTURE_RUNNING,
        CAPTURE_TOO_LONG,
        AUDIO_NO_INPUT,
        AUDIO_FORMAT,
        SPEECH_NO_MODEL,
        SPEECH_MEMORY,
        SPEECH_FAILED,
        SPEECH_BUSY,
        SPEECH_TIMEOUT,
        SPEECH_NO_VOICE,
        SPEECH_TOO_LONG,
        SPEECH_EMPTY,
        SPEECH_CAPTURING,
        TYPING_SECURE_FIELD,
        TYPING_PROTECTED_APP,
        TYPING_NO_FIELD,
        TYPING_MOVED,
        TYPING_LINE_BREAK,
        TYPING_FAILED,
        TYPING_UNFINISHED,
        TYPING_BUSY,
        KEY_PLAIN,
        KEY_RESERVED,
        KEY_TOO_MANY,
        KEY_CONFLICT,
        KEY_UNKNOWN,
        CAPTURE_REPLACEMENTS,
        CAPTURE_STYLES,
        CAPTURE_OPTIONS,
        CAPTURE_TOO_OLD,
        CAPTURE_CANCELLED,
        CAPTURE_NOTHING,
        CAPTURE_NO_REDACT,
    ];

    #[cfg(test)]
    mod tests {
        use super::ALL;

        // T-AUD-26-1
        #[test]
        fn audio_and_speech_codes_are_unique_and_well_formed() {
            let mut seen = std::collections::BTreeSet::new();
            for code in ALL {
                assert!(seen.insert(*code), "{code} twice");
                let (family, name) = code.split_once('.').expect(code);
                assert!(["senses", "capture", "audio", "speech", "typing", "key"].contains(&family));
                let snake = |s: &str| {
                    !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c == '_')
                };
                assert!(snake(family) && snake(name), "{code}");
            }
            for code in [
                "audio.no_input",
                "audio.format",
                "speech.busy",
                "speech.timeout",
                "speech.no_voice",
                "speech.too_long",
                "speech.empty",
                "speech.capturing",
                "capture.spec",
                "capture.state",
            ] {
                assert!(seen.contains(code), "{code} missing");
            }
            assert!(!seen.contains("speech.off") && !seen.contains("speech.language"));
        }
    }
}

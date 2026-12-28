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
    /// The speech model is not installed.
    pub const SPEECH_NO_MODEL: &str = "speech.no_model";
    /// There is not enough memory for the speech model.
    pub const SPEECH_MEMORY: &str = "speech.memory";
    /// The speech model failed.
    pub const SPEECH_FAILED: &str = "speech.failed";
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
        SPEECH_NO_MODEL,
        SPEECH_MEMORY,
        SPEECH_FAILED,
        TYPING_SECURE_FIELD,
        TYPING_PROTECTED_APP,
        TYPING_NO_FIELD,
        TYPING_MOVED,
        TYPING_LINE_BREAK,
        TYPING_FAILED,
        TYPING_UNFINISHED,
    ];
}

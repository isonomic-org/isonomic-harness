// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Dictation (schema part `capture-dictation.v1.json`, revision 15): how
//! dictated text is shaped, the app's own data for one capture, and the
//! two events that say what became of its text.

use super::{AppRef, CaptureId, DeliveryOutcome, InsertMethod, Polish};
use crate::error::ErrorInfo;
use crate::senses::errors;
use serde::{Deserialize, Serialize};

open_enum!(
    /// How dictated text is shaped for the app it goes to.
    Style {
        /// All rules.
        Sentences,
        /// No full stop on one sentence.
        Chat,
        /// Sentences, with a break after a greeting.
        Mail,
        /// Code and terminals: trim and universal fillers only.
        Literal,
    }
);

open_enum!(
    /// A second axis on `chat` and `mail`.
    Tone {
        /// As written.
        Formal,
        /// No final full stop.
        Casual,
        /// No final full stop, and sentences in lower case.
        VeryCasual,
    }
);

open_enum!(
    /// Which spoken commands are turned into marks.
    SpokenLevel {
        /// None.
        Off,
        /// Line and paragraph breaks.
        Layout,
        /// Breaks, punctuation and symbols.
        All,
    }
);

open_enum!(
    /// Script conversion asked of the speech worker.
    Script {
        /// As the recogniser wrote it.
        AsTranscribed,
        /// Simplified characters.
        Simplified,
        /// Traditional characters.
        Traditional,
    }
);

open_enum!(
    /// Why a model clean-up was not used.
    PolishFail {
        /// It did not answer by the deadline.
        Timeout,
        /// It answered nothing.
        Blank,
        /// Its text was much shorter or longer.
        Length,
        /// A number went missing.
        Number,
        /// A term or a mask token went missing.
        Term,
        /// Too few of the words stayed.
        Overlap,
        /// It wrote the delimiter.
        Delimiter,
        /// The step ended in another way.
        Error,
    }
);

open_enum!(
    /// What happened to the clipboard after a paste.
    ClipboardEnd {
        /// Given back as it was.
        Restored,
        /// The text was left as an ordinary entry.
        Kept,
        /// Someone else wrote it meanwhile.
        Changed,
    }
);

open_enum!(
    /// Why a capture held nothing to type.
    EmptyReason {
        /// The microphone gave no sound at all.
        MicSilent,
        /// Sound, but no speech.
        NoSpeech,
    }
);

open_enum!(
    /// How the capture's language is known, strongest first.
    EvidenceKind {
        /// The person chose it.
        Selected,
        /// Detection was limited to the person's languages.
        Constrained,
        /// The speech model detected it.
        ModelDetected,
        /// Detected otherwise.
        Detected,
        /// Detected from the text.
        TextDetected,
        /// Translated into it.
        Translated,
        /// Not known.
        Unknown,
    }
);

/// The language the text rules may rely on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    /// How it is known.
    pub kind: EvidenceKind,
    /// The language tag; absent for `Unknown`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

impl Evidence {
    /// Nothing is known.
    pub fn unknown() -> Self {
        Evidence {
            kind: EvidenceKind::Unknown,
            language: None,
        }
    }
}

/// The dictation app's own data for one capture. Never logged.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DictationSpec {
    /// Exact substitutions, trigger then output (DIC-27).
    pub replacements: Vec<(String, String)>,
    /// The person's style per app id; wins over the built-in table.
    pub styles: Vec<(String, Style)>,
    /// Tone for `chat` and `mail`. `None`: formal.
    pub tone: Option<Tone>,
    /// The person's filler words; `Some(vec![])` switches removal off.
    pub fillers: Option<Vec<String>>,
    /// Languages the person speaks, to restrict detection.
    pub languages: Vec<String>,
    /// Script conversion, passed through to the listener.
    pub script: Option<Script>,
    /// Ask for model clean-up for this capture whatever the preset says.
    pub polish_once: bool,
}

impl DictationSpec {
    /// Most pairs, trigger characters, output characters.
    pub const REPLACEMENTS: (usize, usize, usize) = (200, 60, 4000);
    /// Most style overrides.
    pub const STYLES: usize = 100;
    /// Most filler words and characters in one.
    pub const FILLERS: (usize, usize) = (64, 24);
    /// Most languages.
    pub const LANGUAGES: usize = 5;

    /// Check every limit; the error is the code to answer with. Order:
    /// replacements, styles, fillers, languages. An empty trigger, a
    /// trigger or output with a control character (a line feed is allowed
    /// in the output), and two triggers equal ignoring case are refused.
    pub fn validate(&self) -> Result<(), &'static str> {
        let (pairs, trigger_max, output_max) = Self::REPLACEMENTS;
        let mut seen = std::collections::BTreeSet::new();
        let control =
            |s: &str, feed: bool| s.chars().any(|c| c.is_control() && !(feed && c == '\n'));
        let bad = self.replacements.len() > pairs
            || self.replacements.iter().any(|(t, o)| {
                t.trim().is_empty()
                    || t.chars().count() > trigger_max
                    || o.chars().count() > output_max
                    || control(t, false)
                    || control(o, true)
                    || !seen.insert(t.to_lowercase())
            });
        if bad {
            return Err(errors::CAPTURE_REPLACEMENTS);
        }
        let other = self
            .styles
            .iter()
            .any(|(_, s)| matches!(s, Style::Other(_)));
        if self.styles.len() > Self::STYLES || other {
            return Err(errors::CAPTURE_STYLES);
        }
        let (words, chars) = Self::FILLERS;
        let fillers = self.fillers.as_deref().unwrap_or_default();
        let long = fillers.iter().any(|f| f.chars().count() > chars);
        if fillers.len() > words || long || self.languages.len() > Self::LANGUAGES {
            return Err(errors::CAPTURE_OPTIONS);
        }
        Ok(())
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// `capture.delivered`: what became of a dictation's text. One for each
/// dictation that ended `stopped` or `limit` with text, also when nothing
/// was typed; a redelivery adds another. Revision 3 wrote `app`,
/// `method`, `chars`, `outcome`, `polish`, `text` and `error`; the other
/// fields are revision 15.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaptureDelivered {
    /// The capture.
    pub capture: CaptureId,
    /// The app the text was aimed at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<AppRef>,
    /// How the text was put there; only when it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<InsertMethod>,
    /// How many characters reached the field, where that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chars: Option<u64>,
    /// What became of it.
    pub outcome: DeliveryOutcome,
    /// How it was cleaned up; absent when there was no text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polish: Option<Polish>,
    /// The final text, as typed or as kept. Empty when cancelled or
    /// removed; absent when there was none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Why it was not put there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorInfo>,
    /// The field's role, such as `text area`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// Why the model's text was not used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polish_fail: Option<PolishFail>,
    /// The style used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<Style>,
    /// The tone used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<Tone>,
    /// The language the rules relied on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// What happened to the clipboard, for the paste method.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clipboard: Option<ClipboardEnd>,
    /// A later insertion by the person (paste last).
    #[serde(default, skip_serializing_if = "is_false")]
    pub redelivery: bool,
    /// Audio of this capture that was lost.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lost_ms: Option<u64>,
}

impl CaptureDelivered {
    /// What became of `capture`'s text, with nothing else known yet.
    pub fn new(capture: CaptureId, outcome: DeliveryOutcome) -> Self {
        CaptureDelivered {
            capture,
            app: None,
            method: None,
            chars: None,
            outcome,
            polish: None,
            text: None,
            error: None,
            field: None,
            polish_fail: None,
            style: None,
            tone: None,
            language: None,
            clipboard: None,
            redelivery: false,
            lost_ms: None,
        }
    }

    /// Whether it holds something of revision 15.
    pub(crate) fn is_later(&self) -> bool {
        let old = matches!(
            self.outcome,
            DeliveryOutcome::Ok
                | DeliveryOutcome::Empty
                | DeliveryOutcome::Refused
                | DeliveryOutcome::Failed
                | DeliveryOutcome::Unknown
        );
        !old || self.field.is_some()
            || self.polish_fail.is_some()
            || self.style.is_some()
            || self.tone.is_some()
            || self.language.is_some()
            || self.clipboard.is_some()
            || self.redelivery
            || self.lost_ms.is_some()
    }
}

/// `capture.redacted`: the person removed this dictation's text
/// (revision 15).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureRedacted {
    /// The capture.
    pub capture: CaptureId,
}

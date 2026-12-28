// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Dictation (`docs/dictation.md`): from what was said to the text that is
//! typed into the app the person chose, by rules alone, the same on every
//! machine; the guard on a model's clean-up; the key state machine; and
//! the [`TextSink`](sink::TextSink) an engine implements. Nothing here
//! does I/O.
//!
//! [`shape`] runs the rules in order: [`join`], [`apply_terms`],
//! [`spoken`], [`retract`], [`mask`], [`polish`], [`unmask`]. [`fit`] and
//! [`deliverable`] run later, on the text delivered, for the place it goes.
//!
//! ```
//! use harness_core::capture::{Evidence, EvidenceKind, SpokenLevel, Style};
//! use harness_senses::dictation::{shape, Rules, ShapeInput};
//!
//! let rules = Rules {
//!     style: Style::Sentences,
//!     tone: None,
//!     evidence: Evidence { kind: EvidenceKind::Selected, language: Some("en".into()) },
//!     spoken: SpokenLevel::Layout,
//!     vocabulary: &["Ana".to_owned()],
//!     fillers: None,
//!     replacements: &[],
//! };
//! let segments = ["um we ship", "on Friday new line tell ana"];
//! let shaped = shape(&ShapeInput { segments: &segments, rules });
//! assert_eq!(shaped.text, "We ship on Friday\nTell Ana.");
//! ```

pub mod apps;
mod fit;
mod gate;
mod guard;
mod join;
pub mod keys;
mod language;
mod polish;
mod replace;
mod retract;
pub mod sink;
mod spoken;
mod style;
mod terms;
mod tokens;

pub use fit::{fit, FitContext};
pub use gate::{speech_present, tail_end, QUIET_LEVEL};
pub use guard::{clean_reply, estimate_ms, guard, request_text, CLOSE, OPEN};
pub use join::{join, unspaced};
pub use language::evidence_for;
pub use polish::polish;
pub use replace::{mask, replace, unmask, Masked};
pub use retract::retract;
pub use spoken::spoken;
pub(crate) use style::breaks;
pub use style::{deliverable, style_for, STYLES};
pub use terms::{apply_terms, key, score};

pub(crate) use spoken::is_command;

use crate::words::primary;
use harness_core::capture::{Evidence, EvidenceKind, SpokenLevel, Style, Tone};

/// Everything the text rules need to know about one dictation.
#[derive(Clone, Debug)]
pub struct Rules<'a> {
    /// The target's style.
    pub style: Style,
    /// The tone; `None` is formal.
    pub tone: Option<Tone>,
    /// The language evidence.
    pub evidence: Evidence,
    /// Which spoken commands run.
    pub spoken: SpokenLevel,
    /// The capture's vocabulary (already cut by the capture's validation).
    pub vocabulary: &'a [String],
    /// The person's fillers; `None`: the built-in tiers.
    pub fillers: Option<&'a [String]>,
    /// Exact substitutions.
    pub replacements: &'a [(String, String)],
}

impl Rules<'_> {
    /// The language the rules may rely on, by its primary part: `None`
    /// when the evidence is unknown (rule 7.28.3).
    pub(crate) fn language(&self) -> Option<String> {
        match self.evidence.kind {
            EvidenceKind::Unknown => None,
            _ => self.evidence.language.as_deref().map(primary),
        }
    }

    /// Whether the evidence names `language`.
    pub(crate) fn is(&self, language: &str) -> bool {
        self.language().as_deref() == Some(language)
    }

    /// Whether `word` is one of the person's terms, ignoring case.
    pub(crate) fn is_term(&self, word: &str) -> bool {
        self.vocabulary.iter().any(|t| t.eq_ignore_ascii_case(word))
    }
}

/// What [`shape`] needs.
#[derive(Clone, Debug)]
pub struct ShapeInput<'a> {
    /// The capture's segment texts, in order.
    pub segments: &'a [&'a str],
    /// The rules.
    pub rules: Rules<'a>,
}

/// A dictation's text after the rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shaped {
    /// The rules' text, outputs in place. Empty: nothing to type.
    pub text: String,
    /// The same text with outputs masked, for a clean-up model.
    pub masked: Masked,
}

/// The pipeline: join, apply_terms, spoken, retract, mask, polish, unmask
/// (rule 7.20.1). In the style `literal` only the join, the trim, the
/// universal fillers and the masking run.
pub fn shape(input: &ShapeInput<'_>) -> Shaped {
    let rules = &input.rules;
    let mut text = join(input.segments);
    if rules.style != Style::Literal {
        text = apply_terms(&text, rules.vocabulary);
        text = spoken(&text, rules);
        text = retract(&text, rules);
    }
    let masked = mask(&text, rules);
    let masked = Masked {
        text: polish(&masked.text, rules),
        outputs: masked.outputs,
    };
    let text = unmask(&masked.text, &masked.outputs).unwrap_or_default();
    Shaped { text, masked }
}

/// The text of an ended voice input or dictation for a draft (rule
/// 7.30.2): `shape`, then `fit` with `ctx`, where `before: None` is the
/// start of the draft and no space is added before or after.
pub fn draft_text(input: &ShapeInput<'_>, ctx: &FitContext) -> String {
    let shaped = shape(input).text;
    match ctx.before {
        None => shaped,
        Some(_) => fit(&shaped, ctx, &input.rules),
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;

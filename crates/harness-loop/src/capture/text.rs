// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A dictation's text: the rules' shape for a style, the language
//! evidence, the clean-up path and its request (rule DIC-25), and what is
//! made of the model's reply.

use super::{Capture, Target};
use crate::machine::Session;
use harness_core::capture::*;
use harness_core::*;
use harness_preset::{Delivery, PolishMode};
use harness_senses::dictation::{self, Rules, ShapeInput, Shaped};

/// `auto` uses the model when its estimate is at most this.
const AUTO_MOST_MS: u64 = 1_500;
/// The clean-up's deadline from its start: `auto`, then `model`.
const AUTO_DEADLINE_MS: u64 = 4_000;
const MODEL_DEADLINE_MS: u64 = 60_000;

/// How a dictation's text is cleaned up.
pub(super) enum Cleanup {
    /// By the rules only.
    Rules,
    /// By a clean-up turn with this message, answered by this deadline
    /// (ms from its start).
    Model { content: Vec<Block>, deadline: u64 },
}

/// Tokens of `chars` characters: one in four, rounded up.
fn tokens(chars: usize) -> u64 {
    (chars as u64).div_ceil(4)
}

impl Capture {
    /// The segments' texts and their lengths with their languages.
    fn heard(&self) -> (Vec<&str>, Vec<(Option<&str>, u64)>) {
        let texts = self.said.iter().map(|s| s.text.as_str()).collect();
        let langs = self.said.iter().map(|s| {
            let ms = s.end_ms.saturating_sub(s.start_ms);
            (s.language.as_deref(), ms)
        });
        (texts, langs.collect())
    }

    /// The language evidence of what it heard (rule DIC-28.2).
    pub(super) fn evidence(&self) -> Evidence {
        let (_, langs) = self.heard();
        dictation::evidence_for(self.language.as_deref(), &langs)
    }
}

impl Session {
    /// The tone the app's settings give.
    pub(super) fn tone(&self, spec: &DictationSpec) -> Option<Tone> {
        spec.tone.clone()
    }

    /// The text by the rules, for `style`.
    pub(super) fn shape(&self, i: usize, style: &Style) -> Shaped {
        let c = &self.captures[i];
        let (texts, _) = c.heard();
        let rules = Rules {
            style: style.clone(),
            tone: self.tone(&c.dictation),
            evidence: c.evidence(),
            spoken: self.cfg.preset.capture.spoken.clone(),
            vocabulary: &c.vocabulary,
            fillers: c.dictation.fillers.as_deref(),
            replacements: &c.dictation.replacements,
        };
        dictation::shape(&ShapeInput {
            segments: &texts,
            rules,
        })
    }

    /// The clean-up path (rule DIC-25.1): the rules, or a model.
    pub(super) fn cleanup_path(&self, i: usize, target: &Target, shaped: &Shaped) -> Cleanup {
        let c = &self.captures[i];
        let settings = &self.cfg.preset.capture;
        let asked = match settings.polish {
            _ if c.dictation.polish_once => PolishMode::Model,
            mode => mode,
        };
        let copy_rules = settings.deliver == Delivery::Copy && settings.polish == PolishMode::Rules;
        let never = target.style == Style::Literal
            || target.refuses.is_some()
            || shaped.masked.text.trim().is_empty()
            || copy_rules
            || asked == PolishMode::Rules;
        if never {
            return Cleanup::Rules;
        }
        let request = dictation::request_text(
            target.app.as_ref().map(|a| a.name.as_str()),
            target.field.as_deref(),
            &shaped.masked.text,
        );
        let system: usize = self
            .cfg
            .preset
            .prompt
            .iter()
            .map(|p| p.text.chars().count())
            .sum();
        let prompt = tokens(system + request.chars().count());
        let output = (tokens(shaped.masked.text.chars().count()) * 6).div_ceil(5);
        let deadline = match asked {
            PolishMode::Auto => {
                let (read, write) = self.cfg.polish_rates.unzip();
                match dictation::estimate_ms(prompt, output, read, write) {
                    Some(ms) if ms <= AUTO_MOST_MS => AUTO_DEADLINE_MS,
                    _ => return Cleanup::Rules,
                }
            }
            _ => MODEL_DEADLINE_MS,
        };
        Cleanup::Model {
            content: vec![Block::text(request)],
            deadline,
        }
    }

    /// The output limit of the clean-up turn of the dictation finishing
    /// as `capture`: twice the masked text's tokens and 64.
    pub(crate) fn cleanup_tokens(&self, capture: &CaptureId) -> Option<u32> {
        let c = self.captures.iter().find(|c| c.id == *capture)?;
        let super::State::Finishing(f) = &c.state else {
            return None;
        };
        let masked = f.shaped.as_ref()?.masked.text.chars().count();
        Some(u32::try_from(tokens(masked) * 2 + 64).unwrap_or(u32::MAX))
    }

    /// Whether `capture` is a dictation waiting for its clean-up turn.
    pub(crate) fn polishing(&self, capture: &CaptureId) -> bool {
        self.captures.iter().any(|c| {
            c.id == *capture
                && matches!(&c.state, super::State::Finishing(f)
                    if matches!(f.stage, super::dictation::Stage::Polishing { .. }))
        })
    }
}

/// The model's reply, accepted, or why it is not (rules DIC-25.6 to 9).
pub(super) fn cleanup_text(
    shaped: &Shaped,
    reply: Option<&str>,
    vocabulary: &[String],
    timed_out: bool,
) -> Result<String, PolishFail> {
    let reply = match reply {
        Some(r) => r,
        None if timed_out => return Err(PolishFail::Timeout),
        None => return Err(PolishFail::Error),
    };
    let reply = dictation::clean_reply(reply);
    let masked = &shaped.masked;
    dictation::guard(&masked.text, &reply, vocabulary, masked.outputs.len())?;
    dictation::unmask(&reply, &masked.outputs).ok_or(PolishFail::Term)
}

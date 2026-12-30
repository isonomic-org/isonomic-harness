// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The check of a capture as it is asked for (rule AUD-10.2): its kind and
//! sources, its language; its own words and its title are tidied, never
//! refused.

use super::failed;
use crate::types::HostError;
use harness_core::capture::{language_tag, CaptureKind, CaptureSource};
use harness_core::senses::errors;
use harness_loop::CaptureSpec;
use harness_senses::transcript::Term;
use harness_senses::SenseError;

/// The most of the person's own words a capture takes, the most ways one
/// may sound, and the longest of either.
const MAX_TERMS: usize = 200;
const MAX_SOUNDS: usize = 10;
const MAX_TERM_CHARS: usize = 40;
/// The longest title, in characters.
const MAX_TITLE: usize = 120;

fn refused(message: &str) -> HostError {
    failed(SenseError::new(errors::CAPTURE_SPEC, message))
}

/// What was asked for, tidied, and whether its words were cut to their
/// bound; `capture.spec` naming the field that is wrong.
pub(super) fn check(mut spec: CaptureSpec) -> Result<(CaptureSpec, bool), HostError> {
    use CaptureSource::{Mic, System};
    if matches!(spec.kind, CaptureKind::Other(_)) {
        return Err(refused("kind: not a kind of recording"));
    }
    let mut sources = spec.sources.clone();
    sources.sort_by_key(|s| match s {
        Mic => 0,
        System => 1,
        _ => 2,
    });
    let twice = sources.windows(2).any(|w| w[0] == w[1]);
    let fits = match spec.kind {
        CaptureKind::Meeting => matches!(sources.as_slice(), [Mic] | [System] | [Mic, System]),
        _ => sources == [Mic],
    };
    if twice || !fits {
        return Err(refused("sources: not what this kind of recording hears"));
    }
    spec.sources = sources;
    // A dictation's own options are checked by their bounds, and are for
    // a dictation only.
    if let Some(d) = &spec.dictation {
        let refused_as = |code| {
            failed(SenseError::new(
                code,
                "The dictation options are not valid.",
            ))
        };
        if spec.kind != CaptureKind::Dictation {
            return Err(refused_as(errors::CAPTURE_OPTIONS));
        }
        d.validate().map_err(refused_as)?;
    }
    if let Some(tag) = &spec.language {
        let tag = language_tag(tag).ok_or_else(|| refused("language: not a language tag"))?;
        spec.language = Some(tag);
    }
    let (words, cut) = words(std::mem::take(&mut spec.vocabulary));
    spec.vocabulary = words;
    spec.title = spec.title.and_then(|t| title(&t));
    Ok((spec, cut))
}

/// Each term trimmed; one that is empty, too long, holds a control
/// character or came before is left out; the first 200 are kept.
fn words(terms: Vec<Term>) -> (Vec<Term>, bool) {
    let good = |w: &str| {
        !w.is_empty() && w.chars().count() <= MAX_TERM_CHARS && !w.chars().any(char::is_control)
    };
    let mut kept: Vec<Term> = Vec::new();
    for t in terms {
        let written = t.written.trim().to_owned();
        let seen = kept
            .iter()
            .any(|k| k.written.eq_ignore_ascii_case(&written));
        if !good(&written) || seen {
            continue;
        }
        let sounds = t.sounds_like.iter().map(|s| s.trim().to_owned());
        let sounds_like = sounds.filter(|s| good(s)).take(MAX_SOUNDS).collect();
        kept.push(Term {
            written,
            sounds_like,
        });
    }
    let cut = kept.len() > MAX_TERMS;
    kept.truncate(MAX_TERMS);
    (kept, cut)
}

/// A title trimmed, without control characters, at most 120 characters.
fn title(raw: &str) -> Option<String> {
    let clean: String = raw.chars().filter(|c| !c.is_control()).collect();
    let cut: String = clean.trim().chars().take(MAX_TITLE).collect();
    let cut = cut.trim_end().to_owned();
    (!cut.is_empty()).then_some(cut)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(kind: CaptureKind, sources: Vec<CaptureSource>) -> CaptureSpec {
        CaptureSpec {
            kind,
            sources,
            role: None,
            language: None,
            vocabulary: Vec::new(),
            title: None,
            dictation: None,
        }
    }

    fn code(e: HostError) -> String {
        match e {
            HostError::Capture { code, .. } => code.to_string(),
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn kinds_take_their_own_sources_mic_first() {
        use CaptureSource::*;
        let ok = check(spec(CaptureKind::Meeting, vec![System, Mic])).unwrap();
        assert_eq!(ok.0.sources, [Mic, System]);
        for (kind, sources) in [
            (CaptureKind::Dictation, vec![System]),
            (CaptureKind::VoiceInput, vec![Mic, System]),
            (CaptureKind::Meeting, vec![Mic, Mic]),
            (CaptureKind::Meeting, vec![]),
            (CaptureKind::Other("x".into()), vec![Mic]),
        ] {
            let e = check(spec(kind, sources)).unwrap_err();
            assert_eq!(code(e), "capture.spec");
        }
    }

    #[test]
    fn language_is_a_tag_and_words_and_title_are_tidied() {
        let mut s = spec(CaptureKind::Dictation, vec![CaptureSource::Mic]);
        s.language = Some("pt_br".into());
        s.title = Some("  Weekly\u{7}  ".into());
        let mut words: Vec<Term> = vec![" Maya ".into(), "maya".into(), "".into()];
        words.push(Term::from("x".repeat(41).as_str()));
        words.extend((0..205).map(|n| Term::from(format!("w{n}").as_str())));
        s.vocabulary = words;
        let (s, cut) = check(s).unwrap();
        assert_eq!(s.language.as_deref(), Some("pt-BR"));
        assert_eq!(s.title.as_deref(), Some("Weekly"));
        assert_eq!((s.vocabulary.len(), cut), (200, true));
        assert_eq!(s.vocabulary[0].written, "Maya");
        let mut bad = spec(CaptureKind::Dictation, vec![CaptureSource::Mic]);
        bad.language = Some("".into());
        assert_eq!(code(check(bad).unwrap_err()), "capture.spec");
    }
}

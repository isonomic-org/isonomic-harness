// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A capture's transcript as text (rule AUD-21): paragraphs by source,
//! with times, labels when both sources speak, and a line for each stretch
//! that was lost, paused or slept.

use harness_core::capture::{CaptureSource, GapReason};
use harness_core::{CaptureId, Event, SessionEvent};
use std::ops::Range;

/// A segment as read from a `transcript` event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    /// Where it was heard.
    pub source: CaptureSource,
    /// When it began, from the capture's start.
    pub start_ms: u64,
    /// When it ended.
    pub end_ms: u64,
    /// Its text.
    pub text: String,
    /// It goes on in the source's next segment.
    pub forced: bool,
    /// A remote speaker's number; reserved.
    pub speaker: Option<u32>,
}

/// A gap as read from a `capture.gap` event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gap {
    /// The source; `None` for all of them.
    pub source: Option<CaptureSource>,
    /// Where it starts.
    pub at_ms: u64,
    /// How long it is.
    pub ms: u64,
    /// Why.
    pub reason: GapReason,
}

/// How to write a transcript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Style {
    /// The label of the microphone.
    pub me: String,
    /// The label of the computer's sound.
    pub them: String,
    /// Write `[mm:ss]` before each paragraph.
    pub times: bool,
}

impl Style {
    /// Times on, the labels of `language`.
    pub fn plain(language: &str) -> Self {
        let (me, them) = labels(language);
        Style {
            me: me.into(),
            them: them.into(),
            times: true,
        }
    }
}

/// The speaker labels for a language, by its primary part; English when
/// it is not one of these.
pub fn labels(language: &str) -> (&'static str, &'static str) {
    let primary = language
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_lowercase();
    match primary.as_str() {
        "de" => ("Ich", "Sie"),
        "fr" => ("Moi", "Eux"),
        "es" => ("Yo", "Ellos"),
        "pt" => ("Eu", "Eles"),
        "it" => ("Io", "Loro"),
        "nl" => ("Ik", "Zij"),
        _ => ("Me", "Them"),
    }
}

/// The segments and gaps of one capture, from a log.
pub fn from_log(events: &[SessionEvent], capture: &CaptureId) -> (Vec<Segment>, Vec<Gap>) {
    let (mut segments, mut gaps) = (Vec::new(), Vec::new());
    for e in events {
        match &e.event {
            Event::Transcript(t) if &t.capture == capture => segments.push(Segment {
                source: t.source.clone(),
                start_ms: t.start_ms,
                end_ms: t.end_ms,
                text: t.text.clone(),
                forced: t.forced,
                speaker: t.speaker,
            }),
            Event::CaptureGap(g) if &g.capture == capture => gaps.push(Gap {
                source: g.source.clone(),
                at_ms: g.at_ms,
                ms: g.ms,
                reason: g.reason.clone(),
            }),
            _ => {}
        }
    }
    (segments, gaps)
}

/// Pauses under this long keep a source's segments in one paragraph.
const PARAGRAPH_PAUSE_MS: u64 = 20_000;
/// A paragraph grows to at most this many characters, unless forced.
const PARAGRAPH_CHARS: usize = 600;
/// Lost gaps that start this soon after the one before are one line.
const LOST_JOIN_MS: u64 = 5_000;

fn order(segments: &[Segment]) -> Vec<&Segment> {
    let mut sorted: Vec<&Segment> = segments.iter().collect();
    let rank = |s: &CaptureSource| u8::from(*s != CaptureSource::Mic);
    sorted.sort_by_key(|s| (s.start_ms, rank(&s.source)));
    sorted
}

/// The paragraphs of `segments` after sorting by start, then the
/// microphone first: index ranges into that order.
pub fn turns(segments: &[Segment]) -> Vec<Range<usize>> {
    let sorted = order(segments);
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut chars = 0;
    for (i, s) in sorted.iter().enumerate() {
        let joins = out.last().is_some_and(|r| {
            let prev = sorted[r.end - 1];
            let close = s.start_ms.saturating_sub(prev.end_ms) < PARAGRAPH_PAUSE_MS;
            let fits = chars + 1 + s.text.chars().count() <= PARAGRAPH_CHARS;
            prev.source == s.source && (prev.forced || (close && fits))
        });
        match joins {
            true => {
                out.last_mut().expect("a paragraph").end = i + 1;
                chars += 1 + s.text.chars().count();
            }
            false => {
                out.push(i..i + 1);
                chars = s.text.chars().count();
            }
        }
    }
    out
}

/// `mm:ss`, or `h:mm:ss` from one hour.
pub fn clock(ms: u64) -> String {
    let s = ms / 1_000;
    match s / 3_600 {
        0 => format!("{:02}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

/// About how long: to the nearest 5 s under a minute, at least 5; else to
/// the nearest minute.
fn about(ms: u64) -> String {
    if ms < 60_000 {
        let s = ((ms + 2_500) / 5_000 * 5).max(5);
        return format!("{s} seconds");
    }
    match (ms + 30_000) / 60_000 {
        1 => "1 minute".into(),
        m => format!("{m} minutes"),
    }
}

/// The lines gaps add, at their times: lost gaps close together are one.
fn gap_lines(gaps: &[Gap]) -> Vec<(u64, String)> {
    let mut sorted: Vec<&Gap> = gaps.iter().collect();
    sorted.sort_by_key(|g| g.at_ms);
    let mut out: Vec<(u64, String)> = Vec::new();
    let mut lost: Option<(u64, u64, u64)> = None;
    let say =
        |(at, ms, _): (u64, u64, u64)| (at, format!("(about {} were not captured)", about(ms)));
    for g in sorted {
        match g.reason {
            GapReason::Lost => match &mut lost {
                Some((_, ms, end)) if g.at_ms <= *end + LOST_JOIN_MS => {
                    *ms += g.ms;
                    *end = (*end).max(g.at_ms + g.ms);
                }
                _ => {
                    out.extend(lost.take().map(say));
                    lost = Some((g.at_ms, g.ms, g.at_ms + g.ms));
                }
            },
            GapReason::Paused => out.push((g.at_ms, format!("(paused for about {})", about(g.ms)))),
            GapReason::Slept => out.push((
                g.at_ms,
                format!("(the computer slept for about {})", about(g.ms)),
            )),
            _ => {}
        }
    }
    out.extend(lost.map(say));
    out
}

/// The text of a transcript: one line per paragraph and per gap line, in
/// time order, joined by line feeds.
pub fn render(segments: &[Segment], gaps: &[Gap], style: &Style) -> String {
    let sorted = order(segments);
    let has = |s: CaptureSource| segments.iter().any(|x| x.source == s);
    let labelled = has(CaptureSource::Mic) && has(CaptureSource::System);
    let stamp = |at: u64| match style.times {
        true => format!("[{}] ", clock(at)),
        false => String::new(),
    };
    let mut lines: Vec<(u64, String)> = Vec::new();
    for r in turns(segments) {
        let first = sorted[r.start];
        let texts: Vec<&str> = sorted[r].iter().map(|s| s.text.as_str()).collect();
        let label = match (labelled, &first.source) {
            (false, _) => String::new(),
            (true, CaptureSource::Mic) => format!("{}: ", style.me),
            (true, _) => format!("{}: ", style.them),
        };
        let line = format!("{}{label}{}", stamp(first.start_ms), texts.join(" "));
        lines.push((first.start_ms, line));
    }
    for (at, text) in gap_lines(gaps) {
        let i = lines.partition_point(|(t, _)| *t <= at);
        lines.insert(i, (at, format!("{}{text}", stamp(at))));
    }
    let all: Vec<String> = lines.into_iter().map(|(_, l)| l).collect();
    all.join("\n")
}

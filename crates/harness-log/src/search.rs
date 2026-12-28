// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Searching the text of stored sessions (rules MEM-16 and MEM-19).
//!
//! Only two things are ever searched: the person's own messages (the
//! `text` blocks of a `user` event in a turn the person started) and the
//! text of the model's replies (the `text` blocks of an `assistant` event
//! in a reply step). Tool calls and results, reasoning, context records,
//! summaries, titles, skill blocks, attachments and memory references are
//! never searched, so a search never brings back what a tool read.
//!
//! [`scan`] is the search the in-memory store runs over whole logs; an
//! engine answers from its index by the same rules, and the store suite
//! holds both to them.

use crate::store::{SessionMeta, StoreError};
use harness_core::search::{SessionHit, SessionHits, SessionLine, SessionQuery, Speaker};
use harness_core::text::{fold, words};
use harness_core::*;
use std::collections::BTreeMap;

pub use harness_core::search::{PASSAGE, PASSAGE_WITHIN};

/// Matching sessions read before fork families are folded.
pub const OVER_READ: usize = 300;
/// Hits of a search without `within` when the query asks for none.
const LIMIT: u32 = 5;
/// Hits within one session when the query asks for none.
const LIMIT_WITHIN: u32 = 200;

/// The searchable text of one event, with its speaker. `purpose` is the
/// purpose of the step the event belongs to; `cause` the cause of its
/// turn. `None` for everything else, and for an event without text.
pub fn searchable_text(
    event: &SessionEvent,
    purpose: Option<&Purpose>,
    cause: Option<&Cause>,
) -> Option<(Speaker, String)> {
    let (speaker, content) = match &event.event {
        Event::User(u) if cause == Some(&Cause::User) => (Speaker::You, &u.content),
        Event::Assistant(a) if purpose == Some(&Purpose::Reply) => (Speaker::Assistant, &a.content),
        _ => return None,
    };
    let texts: Vec<&str> = content
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let text = texts.join("\n");
    (!text.trim().is_empty()).then_some((speaker, text))
}

/// Whether `c` is of a script written without spaces between words
/// (rule MEM-16.3).
pub fn unspaced(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x30FF | 0x3400..=0x9FFF | 0xAC00..=0xD7AF | 0x0E00..=0x0E7F)
}

/// How often `word` occurs in `text`: as a whole word, or inside a run
/// for a word of an unspaced script.
fn count(word: &str, folded: &str, runs: &[String]) -> usize {
    if word.chars().any(unspaced) {
        folded.matches(word).count()
    } else {
        runs.iter().filter(|r| *r == word).count()
    }
}

/// How often the folded `words` occur in `text`; 0 unless every word
/// occurs.
pub fn occurrences(text: &str, words_: &[String]) -> usize {
    if words_.is_empty() {
        return 0;
    }
    let (folded, runs) = (fold(text), words(text));
    let mut total = 0;
    for w in words_ {
        match count(w, &folded, &runs) {
            0 => return 0,
            n => total += n,
        }
    }
    total
}

/// Whether every word occurs.
pub fn matches(text: &str, words_: &[String]) -> bool {
    occurrences(text, words_) > 0
}

/// The byte where the first matched word starts in `text`, or 0.
fn first_match(text: &str, words_: &[String]) -> usize {
    let mut start = None;
    for (i, c) in text.char_indices() {
        let in_word = c.is_alphanumeric();
        match (in_word, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                if let Some(at) = run_match(&text[s..i], s, words_) {
                    return at;
                }
                start = None;
            }
            _ => {}
        }
    }
    start
        .and_then(|s| run_match(&text[s..], s, words_))
        .unwrap_or(0)
}

fn run_match(run: &str, at: usize, words_: &[String]) -> Option<usize> {
    let folded = fold(run);
    words_
        .iter()
        .any(|w| match w.chars().any(unspaced) {
            true => folded.contains(w.as_str()),
            false => folded == *w,
        })
        .then_some(at)
}

fn floor(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// At most `max` bytes of `text` around the first matched word: from up
/// to `max / 3` bytes before it, cut on character boundaries, `...` at
/// each cut end (counted in `max`). Line breaks become spaces.
pub fn passage(text: &str, words_: &[String], max: u32) -> String {
    let text: String = text
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    let max = max as usize;
    if text.len() <= max {
        return text;
    }
    let at = first_match(&text, words_);
    let start = floor(&text, at.saturating_sub(max / 3));
    let lead = if start > 0 { 3 } else { 0 };
    let room = max.saturating_sub(lead);
    let (end, trail) = match start + room >= text.len() {
        true => (text.len(), ""),
        false => (floor(&text, start + room.saturating_sub(3)), "..."),
    };
    let lead = if start > 0 { "..." } else { "" };
    format!("{lead}{}{trail}", &text[start..end])
}

/// Whether the log held untrusted content at or before `upto`: an ok
/// result of a tool that ingests untrusted content (by the latest
/// `step.start` spec), a result of a personal skill or a tainted memory,
/// an instruction file shown that the person did not mark, a personal
/// `skill` block, or a turn a capture started.
pub fn held_untrusted(events: &[SessionEvent], upto: Seq) -> bool {
    first_untrusted(events).is_some_and(|first| first <= upto)
}

/// The seq of the first event that brought untrusted content, by the
/// rule of [`held_untrusted`].
pub fn first_untrusted(events: &[SessionEvent]) -> Option<Seq> {
    let mut specs: BTreeMap<String, Vec<Effect>> = BTreeMap::new();
    let mut calls: BTreeMap<CallId, String> = BTreeMap::new();
    for e in events {
        let found = match &e.event {
            Event::StepStart(s) => {
                for t in s.tools.iter().flatten() {
                    specs.insert(t.name.clone(), t.effects.clone());
                }
                false
            }
            Event::ToolCall(c) => {
                calls.insert(c.call.clone(), c.tool.clone());
                false
            }
            Event::ToolResult(r) if r.outcome == ToolOutcome::Ok => {
                let tool = calls.get(&r.call).map(String::as_str).unwrap_or("");
                let effects = specs.get(tool).map(Vec::as_slice).unwrap_or(&[]);
                effects.contains(&Effect::IngestsUntrustedContent)
                    || skills::personal_text(tool, r.meta.as_ref())
                    || memory::untrusted_result(tool, r.meta.as_ref())
            }
            Event::System(s) => s
                .context
                .as_ref()
                .is_some_and(|c| c.instructions.iter().any(|i| i.shown > 0 && !i.trusted)),
            Event::User(u) => u
                .content
                .iter()
                .any(|b| matches!(b, Block::Skill(s) if s.root == "personal")),
            Event::TurnStart(t) => crate::history::outside::is_capture(&t.cause),
            _ => false,
        };
        if found {
            return Some(e.seq);
        }
    }
    None
}

/// Each event with the purpose of its step and the cause of its turn.
fn walk(events: &[SessionEvent]) -> Vec<(&SessionEvent, Option<Purpose>, Option<Cause>)> {
    let mut purposes: BTreeMap<StepId, Purpose> = BTreeMap::new();
    let mut causes: BTreeMap<TurnId, Cause> = BTreeMap::new();
    let mut out = Vec::with_capacity(events.len());
    for e in events {
        match (&e.event, &e.step, &e.turn) {
            (Event::StepStart(s), Some(step), _) => {
                purposes.insert(step.clone(), s.purpose.clone());
            }
            (Event::TurnStart(t), _, Some(turn)) => {
                causes.insert(turn.clone(), t.cause.clone());
            }
            _ => {}
        }
        let purpose = e.step.as_ref().and_then(|s| purposes.get(s)).cloned();
        let cause = e.turn.as_ref().and_then(|t| causes.get(t)).cloned();
        out.push((e, purpose, cause));
    }
    out
}

/// The searchable messages of a log, in order, before `before`.
pub fn lines(events: &[SessionEvent], before: Option<Seq>) -> Vec<SessionLine> {
    let first = first_untrusted(events);
    walk(events)
        .into_iter()
        .filter(|(e, _, _)| before.is_none_or(|b| e.seq < b))
        .filter_map(|(e, p, c)| {
            let (speaker, text) = searchable_text(e, p.as_ref(), c.as_ref())?;
            Some(SessionLine {
                seq: e.seq,
                at: e.at,
                speaker,
                text,
                untrusted: first.is_some_and(|f| f <= e.seq),
            })
        })
        .collect()
}

fn hit(meta: &SessionMeta, line: Option<(&SessionLine, String)>, untrusted: bool) -> SessionHit {
    let (seq, at, speaker, passage) = match line {
        Some((l, p)) => (l.seq, l.at, l.speaker, p),
        None => (0, meta.updated_at, Speaker::You, String::new()),
    };
    SessionHit {
        session: meta.id.clone(),
        app: meta.app.clone(),
        title: meta.title.clone(),
        updated_at: meta.updated_at,
        seq,
        at,
        speaker,
        passage,
        untrusted,
    }
}

fn bad_cursor() -> StoreError {
    StoreError::Backend("invalid input: the cursor is not one this store gave".into())
}

/// `<updated_at>:<session id>`.
fn cursor(text: &str) -> Result<(Millis, SessionId), StoreError> {
    let (at, id) = text.split_once(':').ok_or_else(bad_cursor)?;
    let at = at.parse().map_err(|_| bad_cursor())?;
    Ok((at, SessionId::from(id)))
}

/// The root of `id`'s fork family.
fn root(id: &SessionId, metas: &BTreeMap<SessionId, &SessionMeta>) -> SessionId {
    let mut at = id.clone();
    for _ in 0..metas.len() {
        match metas.get(&at).and_then(|m| m.forked_from.as_ref()) {
            Some((parent, _)) if metas.contains_key(parent) => at = parent.clone(),
            _ => break,
        }
    }
    at
}

/// The search over whole logs that the in-memory store runs.
pub fn scan(
    sessions: &[(SessionMeta, Vec<SessionEvent>)],
    query: &SessionQuery,
) -> Result<SessionHits, StoreError> {
    let max = match query.passage {
        0 if query.within.is_some() => PASSAGE_WITHIN,
        0 => PASSAGE,
        n => n,
    };
    let reached = |m: &SessionMeta| {
        m.class == SessionClass::Interactive && query.owner.as_ref().is_none_or(|o| *o == m.app)
    };
    if let Some(within) = &query.within {
        let Some((meta, events)) = sessions.iter().find(|(m, _)| &m.id == within && reached(m))
        else {
            return Ok(SessionHits::default());
        };
        let limit = if query.limit == 0 {
            LIMIT_WITHIN
        } else {
            query.limit
        } as usize;
        let from: Seq = match &query.cursor {
            Some(c) => c.parse().map_err(|_| bad_cursor())?,
            None => 0,
        };
        let found: Vec<SessionHit> = lines(events, query.before)
            .iter()
            .filter(|l| l.seq > from && matches(&l.text, &query.words))
            .map(|l| {
                let p = passage(&l.text, &query.words, max);
                hit(meta, Some((l, p)), l.untrusted)
            })
            .collect();
        let next = (found.len() > limit).then(|| found[limit - 1].seq.to_string());
        let hits = found.into_iter().take(limit).collect();
        return Ok(SessionHits { hits, next });
    }
    let after = query.cursor.as_deref().map(cursor).transpose()?;
    let mut candidates: Vec<&(SessionMeta, Vec<SessionEvent>)> = sessions
        .iter()
        .filter(|(m, _)| reached(m) && query.skip.as_ref() != Some(&m.id))
        .collect();
    candidates.sort_by(|(a, _), (b, _)| b.updated_at.cmp(&a.updated_at).then(a.id.cmp(&b.id)));
    let metas: BTreeMap<SessionId, &SessionMeta> =
        sessions.iter().map(|(m, _)| (m.id.clone(), m)).collect();
    let mut families = Vec::new();
    let mut found = Vec::new();
    for (meta, events) in candidates {
        if found.len() >= OVER_READ {
            break;
        }
        let seen = |(at, id): &(Millis, SessionId)| {
            meta.updated_at > *at || (meta.updated_at == *at && meta.id <= *id)
        };
        if after.as_ref().is_some_and(seen) {
            continue;
        }
        let best = match query.words.is_empty() {
            true => None,
            false => {
                let all = lines(events, None);
                let best = all
                    .iter()
                    .map(|l| (occurrences(&l.text, &query.words), l))
                    .filter(|(n, _)| *n > 0)
                    .max_by(|(a, x), (b, y)| a.cmp(b).then(x.seq.cmp(&y.seq)));
                match best {
                    Some((_, l)) => Some(l.clone()),
                    None => continue,
                }
            }
        };
        let family = root(&meta.id, &metas);
        if families.contains(&family) {
            continue;
        }
        families.push(family);
        let untrusted = best.as_ref().is_some_and(|l| l.untrusted);
        let line = best
            .as_ref()
            .map(|l| (l, passage(&l.text, &query.words, max)));
        found.push(hit(meta, line, untrusted));
    }
    let limit = if query.limit == 0 { LIMIT } else { query.limit } as usize;
    let next = (found.len() > limit).then(|| {
        let last = &found[limit - 1];
        format!("{}:{}", last.updated_at, last.session)
    });
    found.truncate(limit);
    Ok(SessionHits { hits: found, next })
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;

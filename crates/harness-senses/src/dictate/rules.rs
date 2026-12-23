// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The rules behind [`polish`](super::polish), each a pass over the words.

use super::lists::{of, ABBREVIATIONS, FILLERS, LEAD_INS, REAL_REPEATS, SLIPS};
use super::Style;
use crate::words::{fold, is_number, parts};

/// A word with its marks.
#[derive(Clone, Debug)]
struct Word {
    text: String,
    /// A clause starts with it.
    opens: bool,
    /// A command may start with it: where a clause starts, where a segment
    /// starts, and at a capital after "p.m.".
    may_command: bool,
}

#[derive(Clone, Debug)]
enum Item {
    Word(Word),
    /// This many line feeds.
    Break(usize),
}

/// Marks that close a quotation or a bracket.
const CLOSERS: &[char] = &['"', '\'', ')', ']', '}', '\u{201d}', '\u{2019}', '»', '”'];
const ENDS_SENTENCE: &[char] = &['.', '!', '?', '…', '。', '！', '？', '؟', '।'];
const ENDS_CLAUSE: &[char] = &[
    '.', '!', '?', '…', '。', '！', '？', '؟', '।', ',', ';', ':', '،', '؛', '，', '、', '—', '–',
];

/// Code editors and terminals: fillers go, nothing else changes.
pub(super) fn literal(text: &str, language: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        out.extend(
            without_fillers(line, language, false)
                .into_iter()
                .map(|w| w.text),
        );
    }
    out.join(" ")
}

/// Every rule, for text in sentences.
pub(super) fn sentences(text: &str, style: Style, language: &str) -> String {
    let mut items: Vec<Item> = Vec::new();
    // A recogniser that writes marks shows where clauses end; a segment
    // may then end mid-clause, at any pause. Without marks, segments are
    // the only clauses there are.
    let marked = text.split_whitespace().any(ends_clause);
    for line in text.lines() {
        let mut words = without_fillers(line, language, true);
        if let (Some(first), Some(Item::Word(before))) = (words.first_mut(), items.last()) {
            first.opens = !marked || ends_clause(&before.text);
        }
        if language != "en" {
            items.extend(words.into_iter().map(Item::Word));
            continue;
        }
        match layout(&plain(&words)) {
            Some(feeds) => items.push(Item::Break(feeds)),
            None => corrected(words, &mut items),
        }
    }
    once(&mut items, language);
    let ends = capitals(&mut items, language);
    ending(&mut items, style, ends);
    write(&items)
}

/// Is this whole segment (folded words, single spaces) a spoken command?
pub(crate) fn is_command(words: &str) -> bool {
    layout(words).is_some() || words == "scratch that"
}

fn layout(words: &str) -> Option<usize> {
    match words {
        "new line" | "newline" => Some(1),
        "new paragraph" => Some(2),
        _ => None,
    }
}

fn plain(words: &[Word]) -> String {
    let cores: Vec<String> = words.iter().map(|w| fold(parts(&w.text).core)).collect();
    cores.join(" ")
}

/// Do the marks after this word end a clause? Not in "Dr." or "J.".
fn ends_clause(token: &str) -> bool {
    parts(token).trail.contains(ENDS_CLAUSE) && !is_abbreviation(token)
        || (parts(token).core.is_empty() && token.contains(ENDS_CLAUSE))
}

/// Does the sentence end here, so that the next word gets a capital? Dots
/// that trail off do not say so.
fn ends_sentence(token: &str, language: &str) -> bool {
    let p = parts(token);
    let marks = if p.core.is_empty() { p.lead } else { p.trail };
    let marks = marks.trim_end_matches(CLOSERS);
    if !marks.ends_with(ENDS_SENTENCE) || marks.ends_with("..") || marks.ends_with('…') {
        return false;
    }
    // "am 3. Mai": a German ordinal.
    let ordinal = language == "de" && marks == "." && p.core.chars().all(|c| c.is_ascii_digit());
    !is_abbreviation(token) && !(ordinal && !p.core.is_empty())
}

/// "Dr.", "e.g.", "p.m.", "J.": the full stop belongs to the word.
fn is_abbreviation(token: &str) -> bool {
    let p = parts(token);
    if !p.trail.starts_with('.') || p.trail.contains(['!', '?', ',']) {
        return false;
    }
    let word = fold(p.core);
    let mut letters = word.chars();
    let initial = letters.next().is_some_and(char::is_alphabetic) && letters.next().is_none();
    let dotted = word.contains('.') && word.split('.').all(|w| w.chars().count() == 1);
    // A sentence can end in "I".
    (initial && word != "i") || dotted || ABBREVIATIONS.contains(&word.as_str())
}

/// The words of one segment without its fillers. In `prose` a comma or full
/// stop that stands alone joins the word before; in a command it is a word.
fn without_fillers(line: &str, language: &str, prose: bool) -> Vec<Word> {
    let fillers = of(FILLERS, language).unwrap_or_default();
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let mut out: Vec<Word> = Vec::new();
    let mut opens = true;
    // Marks that stood before a removed filler and belong to what follows.
    let mut carried = String::new();
    for (i, token) in tokens.iter().enumerate() {
        if let (true, "," | ".", Some(before)) = (prose, *token, out.last_mut()) {
            before.text.push_str(token);
            opens = ends_clause(&before.text);
            continue;
        }
        if !is_filler(token, fillers) {
            let capital = parts(token).core.starts_with(char::is_uppercase);
            let dotted = out.last().is_some_and(|w| w.text.ends_with('.'));
            out.push(Word {
                text: format!("{carried}{token}"),
                opens,
                may_command: opens || (capital && dotted),
            });
            carried.clear();
            opens = ends_clause(token);
            continue;
        }
        let p = parts(token);
        // "(um)" goes with its brackets.
        let wrapped = !p.lead.is_empty() && p.trail.contains(CLOSERS);
        if !wrapped {
            carried.push_str(p.lead);
        }
        opens |= ends_clause(token);
        let next = tokens[i + 1..].iter().find(|t| !is_filler(t, fillers));
        if is_dash(out.last().map(|w| w.text.as_str())) && is_dash(next.copied()) {
            out.pop();
        }
        let Some(before) = out.last_mut() else {
            continue;
        };
        // The commas around a filler are its own, but two numbers stay two.
        let number = |t: &str| is_number(&fold(parts(t).core));
        let list = number(&before.text) && next.is_some_and(|t| number(t));
        let last = i + 1 == tokens.len();
        if before.text.ends_with(',') && !list && (last || p.trail.starts_with(',')) {
            before.text.pop();
        }
        let mark = p.trail.trim_end_matches(CLOSERS);
        let single = matches!(mark, "." | "!" | "?");
        if single && !parts(&before.text).trail.contains(ENDS_SENTENCE) {
            let kept = before.text.trim_end_matches(',').len();
            before.text.truncate(kept);
            before.text.push_str(mark);
        }
        if !wrapped {
            let closers = p.trail.chars().filter(|c| CLOSERS.contains(c));
            before.text.extend(closers);
        }
    }
    out
}

fn is_filler(token: &str, fillers: &[&str]) -> bool {
    let p = parts(token);
    let quoted = p.lead.contains(['"', '\u{201c}', '«', '\'']) && p.trail.contains(CLOSERS);
    // "¿Eh?" is a question, and "ER" in capitals is the name of something.
    let asked = p.lead.contains(['¿', '¡']);
    let shouted = p.core.chars().count() > 1 && !p.core.chars().any(char::is_lowercase);
    !quoted && !asked && !shouted && fillers.contains(&fold(p.core).as_str())
}

fn is_dash(token: Option<&str>) -> bool {
    matches!(token, Some("—" | "–" | "-"))
}

/// Add a segment's words, taking back the clause before "scratch that" or
/// "no wait" where one starts a clause. A pause often comes first, so
/// "scratch that" also reaches the segment before; "no wait" does not,
/// because people begin a sentence with it.
fn corrected(words: Vec<Word>, items: &mut Vec<Item>) {
    let start = items.len();
    let mut at = 0;
    let mut opens = false;
    while at < words.len() {
        if let Some((reaches_back, count)) = correction(&words[at..]) {
            let floor = if reaches_back { 0 } else { start };
            if take_back(items, floor) {
                at += count;
                opens = true;
                continue;
            }
        }
        let mut word = words[at].clone();
        word.opens |= opens;
        opens = false;
        items.push(Item::Word(word));
        at += 1;
    }
}

/// Is this a correction? Whether it reaches the segment before, and how
/// many words it takes, with the small words that lead into it. A mark or
/// the end of the segment must follow: "scratch that off the list" and "no
/// wait at the door" are not corrections.
fn correction(words: &[Word]) -> Option<(bool, usize)> {
    let first = words.first()?;
    // Quoted, it is what someone said.
    if !first.may_command || !parts(&first.text).lead.is_empty() {
        return None;
    }
    let pair = |at: usize| {
        let (first, second) = (words.get(at)?, words.get(at + 1)?);
        let (a, b) = (parts(&first.text), parts(&second.text));
        let next = words.get(at + 2).map(|w| w.text.as_str());
        let closed = !b.trail.is_empty() || at + 2 == words.len() || is_dash(next);
        let count = at + 2 + usize::from(is_dash(next));
        match (fold(a.core).as_str(), a.trail, fold(b.core).as_str()) {
            ("scratch", "", "that") if closed => Some((true, count)),
            ("no", ",", "wait") if closed => Some((false, count)),
            // "How long is the queue? No wait." is an answer.
            ("no", "", "wait") if b.trail == "," => Some((false, count)),
            _ => None,
        }
    };
    // "No." alone is an answer too, not the start of a correction.
    let lead = |w: &Word| {
        let p = parts(&w.text);
        matches!(p.trail, "" | ",") && LEAD_INS.contains(&fold(p.core).as_str())
    };
    let led = words.iter().take_while(|w| lead(w)).count();
    // "No, wait, scratch that" is one correction, so the longest wins.
    pair(led).or_else(|| (0..led).find_map(pair))
}

/// Remove the last clause, back to where it opened, but not past a break
/// or `floor`. False: there was none.
fn take_back(items: &mut Vec<Item>, floor: usize) -> bool {
    let before = items.len();
    while items.len() > floor {
        let Some(Item::Word(word)) = items.last() else {
            break;
        };
        let opened = word.opens;
        items.pop();
        if opened {
            break;
        }
    }
    items.len() < before
}

/// A word said twice in a row is kept once, with the first one's capital
/// and the last one's marks. Numbers are never touched.
fn once(items: &mut Vec<Item>, language: &str) {
    let Some(real) = of(REAL_REPEATS, language) else {
        return;
    };
    let slips = of(SLIPS, language).unwrap_or_default();
    let mut out: Vec<Item> = Vec::with_capacity(items.len());
    for item in items.drain(..) {
        if let (Some(Item::Word(last)), Item::Word(next)) = (out.last_mut(), &item) {
            if let Some(merged) = merged(&last.text, &next.text, real, slips) {
                last.text = merged;
                continue;
            }
        }
        out.push(item);
    }
    *items = out;
}

fn merged(last: &str, next: &str, real: &[&str], slips: &[&str]) -> Option<String> {
    let (a, b) = (parts(last), parts(next));
    let word = fold(a.core);
    if word.is_empty() || word != fold(b.core) || !b.lead.is_empty() {
        return None;
    }
    let slip = slips.contains(&word.as_str());
    if !(a.trail.is_empty() || a.trail == "," && slip) {
        return None;
    }
    if is_number(&word) || real.contains(&word.as_str()) {
        return None;
    }
    // "I got an A, a B": a letter's name, then a word.
    if word.chars().count() == 1 && a.core != b.core {
        return None;
    }
    // A letter spelled out ("w w w"), or a name of two equal words.
    let capital = |w: &str| w.chars().next().is_some_and(char::is_uppercase);
    let name = capital(a.core) && capital(b.core) && !word.starts_with('i');
    if (word.chars().count() == 1 && !slip) || name && !slip {
        return None;
    }
    Some(format!("{}{}{}", a.lead, a.core, b.trail))
}

/// A capital for the first letter of each sentence and the English "I".
/// Returns how many sentences ended before the last word.
fn capitals(items: &mut [Item], language: &str) -> usize {
    let mut start = true;
    let mut ends = 0;
    let count = items.len();
    for (i, item) in items.iter_mut().enumerate() {
        let Item::Word(word) = item else {
            start = true;
            continue;
        };
        let p = parts(&word.text);
        if p.core.is_empty() {
            start |= ends_sentence(&word.text, language);
            continue;
        }
        let me = language == "en"
            && !p.lead.contains('(')
            && (p.core == "i" || p.core.starts_with("i'") || p.core.starts_with("i\u{2019}"));
        // "eBook", "example.com" and "a_b" are written as they are.
        let ordinary = p
            .core
            .chars()
            .all(|c| c.is_lowercase() || !c.is_alphanumeric() && !".@/_:\\".contains(c));
        let next = ends_sentence(&word.text, language);
        if me || (start && ordinary && !p.lead.contains(['@', '#', '/', '-', '.', '_'])) {
            if let Some(text) = capital(&word.text, p.lead.len(), language) {
                word.text = text;
            }
        }
        start = next;
        if next && i + 1 < count {
            ends += 1;
        }
    }
    ends
}

fn capital(token: &str, at: usize, language: &str) -> Option<String> {
    let first = token[at..].chars().next()?;
    // Georgian has capitals in the tables but not at the start of a
    // sentence.
    if ('\u{10d0}'..='\u{10ff}').contains(&first) {
        return None;
    }
    let mut upper = first.to_uppercase();
    let one = match (first, upper.next(), upper.next()) {
        ('i', ..) if matches!(language, "tr" | "az") => 'İ',
        (_, Some(one), None) => one,
        _ => return None,
    };
    let rest = &token[at + first.len_utf8()..];
    Some(format!("{}{one}{rest}", &token[..at]))
}

/// A final mark where the text ends without one.
fn ending(items: &mut [Item], style: Style, ends: usize) {
    let Some(Item::Word(last)) = items.last_mut() else {
        return;
    };
    if last.text.ends_with(',') {
        last.text.pop();
    }
    if style == Style::Chat && ends == 0 {
        return;
    }
    let mark = match last.text.trim_end_matches(CLOSERS).chars().next_back() {
        Some('\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}') => '。',
        Some('\u{0900}'..='\u{097f}') => '।',
        // Thai, Lao, Burmese and Khmer end a sentence without a mark.
        Some('\u{0e00}'..='\u{0eff}' | '\u{1000}'..='\u{109f}' | '\u{1780}'..='\u{17ff}') => return,
        Some(c) if c.is_alphanumeric() || "%€$£°".contains(c) => '.',
        _ => return,
    };
    last.text.push(mark);
}

/// The text, with one space after it unless it ends in a break.
fn write(items: &[Item]) -> String {
    let mut out = String::new();
    for item in items {
        match item {
            Item::Word(word) => {
                out.push_str(&word.text);
                out.push(' ');
            }
            Item::Break(feeds) => {
                if out.ends_with(' ') {
                    out.pop();
                }
                out.extend(std::iter::repeat_n('\n', *feeds));
            }
        }
    }
    out
}

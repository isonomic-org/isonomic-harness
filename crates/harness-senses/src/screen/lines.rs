// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! View lines: the grammar a window is read in, its escaping, the header of
//! a read, narrowing by `find`, and the limits that follow from the
//! result cap.
//!
//! A line is two spaces per depth, a role of [`ROLES`], then, each
//! optional and in this order, the name in double quotes, ` = ` and the
//! value in double quotes, one ` (word)` per state of [`STATES`], and
//! ` [ref=eN]` or ` [ref=oN]`. Text from the screen is escaped before it is
//! written, so a name can never close its quotes or forge a ref.

use super::lists::{ROLES, STATES};
use super::{ScreenView, ViewSource};

/// The longest name kept, in characters.
pub const NAME_MAX: usize = 120;
/// The longest value kept, in characters.
pub const VALUE_MAX: usize = 200;

/// One parsed view line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Indent depth: two spaces each.
    pub depth: usize,
    /// One of `ROLES`.
    pub role: String,
    /// Its name.
    pub name: Option<String>,
    /// Its value.
    pub value: Option<String>,
    /// Words of `STATES`, in that order.
    pub states: Vec<String>,
    /// `e7` or `o4`.
    pub r#ref: Option<String>,
}

/// Whether `text` is a ref: `e` or `o` and a number.
pub(crate) fn is_ref(text: &str) -> bool {
    let mut chars = text.chars();
    matches!(chars.next(), Some('e' | 'o')) && text.len() > 1 && chars.all(|c| c.is_ascii_digit())
}

/// Parse one line of a view. `None` when it is not one: an odd indent, an
/// unknown role or state, an unclosed quote, or anything after the ref.
pub fn parse_line(line: &str) -> Option<Line> {
    let body = line.trim_start_matches(' ');
    let indent = line.len() - body.len();
    if indent % 2 != 0 {
        return None;
    }
    let (role, mut rest) = body.split_at(body.find(' ').unwrap_or(body.len()));
    if !ROLES.contains(&role) {
        return None;
    }
    let mut out = Line {
        depth: indent / 2,
        role: role.to_owned(),
        name: None,
        value: None,
        states: Vec::new(),
        r#ref: None,
    };
    if let Some(r) = rest.strip_prefix(" \"") {
        let end = r.find('"')?;
        out.name = Some(r[..end].to_owned());
        rest = &r[end + 1..];
    }
    if let Some(r) = rest.strip_prefix(" = \"") {
        let end = r.find('"')?;
        out.value = Some(r[..end].to_owned());
        rest = &r[end + 1..];
    }
    while let Some(r) = rest.strip_prefix(" (") {
        let end = r.find(')')?;
        let word = &r[..end];
        let place = STATES.iter().position(|s| *s == word)?;
        let last = (out.states.last()).and_then(|l| STATES.iter().position(|s| s == l));
        if last.is_some_and(|l| l >= place) {
            return None;
        }
        out.states.push(word.to_owned());
        rest = &r[end + 1..];
    }
    if let Some(r) = rest.strip_prefix(" [ref=") {
        let r = r.strip_suffix(']')?;
        if !is_ref(r) {
            return None;
        }
        out.r#ref = Some(r.to_owned());
        rest = "";
    }
    rest.is_empty().then_some(out)
}

/// Write a line. `parse_line(&format_line(l)) == Some(l)` for every valid
/// `l`; a name or value that is not escaped is escaped first.
pub fn format_line(l: &Line) -> String {
    let mut out = "  ".repeat(l.depth);
    out.push_str(&l.role);
    if let Some(name) = &l.name {
        out.push_str(&format!(" \"{}\"", escape(name)));
    }
    if let Some(value) = &l.value {
        out.push_str(&format!(" = \"{}\"", escape(value)));
    }
    for s in &l.states {
        out.push_str(&format!(" ({s})"));
    }
    if let Some(r) = &l.r#ref {
        out.push_str(&format!(" [ref={r}]"));
    }
    out
}

/// Make text safe inside quotes: every control character, line breaks
/// and tabs among them, becomes a space; `"` becomes `'`; `[` becomes `(`
/// and `]` becomes `)`.
pub fn escape(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            c if c.is_control() => ' ',
            '"' => '\'',
            '[' => '(',
            ']' => ')',
            c => c,
        })
        .collect()
}

/// Cut to `max` characters, ending in `…` when cut.
pub fn cut(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

/// A line made safe: name and value cut to their limits and escaped.
pub(crate) fn clean(mut l: Line) -> Line {
    l.name = l.name.map(|n| escape(&cut(&n, NAME_MAX)));
    l.value = l.value.map(|v| escape(&cut(&v, VALUE_MAX)));
    l
}

/// The lines of a view's text that parse, made safe (rule 4.3), and how
/// many did not parse.
pub(crate) fn parse_view(text: &str) -> (Vec<Line>, usize) {
    let mut kept = Vec::new();
    let mut dropped = 0;
    for raw in text.lines().filter(|l| !l.trim().is_empty()) {
        match parse_line(raw) {
            Some(l) => kept.push(clean(l)),
            None => dropped += 1,
        }
    }
    (kept, dropped)
}

/// Names joined by `, `, at most `max`, then `, and N more`.
pub(crate) fn names(list: &[String], max: usize) -> String {
    let mut out = list[..list.len().min(max)].join(", ");
    if list.len() > max {
        out.push_str(&format!(", and {} more", list.len() - max));
    }
    out
}

/// The header line of a read: app, window, source, the other apps and
/// what was passed over.
pub fn header(view: &ScreenView) -> String {
    let source = match (view.source, view.partial) {
        (ViewSource::Tree, false) => "tree",
        (ViewSource::Tree, true) => "tree, partly read",
        (ViewSource::Recognised, false) => "recognised",
        (ViewSource::Recognised, true) => "recognised, partly read",
    };
    let mut out = format!(
        "App: {}. Window: \"{}\" ({source}).",
        escape(&view.app.name),
        escape(&cut(&view.window, NAME_MAX))
    );
    if !view.others.is_empty() {
        let others: Vec<String> = view.others.iter().map(|a| escape(&a.name)).collect();
        out.push_str(&format!(" Other apps: {}.", names(&others, 8)));
    }
    for s in &view.skipped {
        out.push_str(&format!(" Skipped: {}.", escape(s)));
    }
    out
}

/// The words of a line `find` looks in: role, name, value and states.
fn words(l: &Line) -> String {
    let mut out = l.role.clone();
    for part in [&l.name, &l.value].into_iter().flatten() {
        out.push(' ');
        out.push_str(part);
    }
    for s in &l.states {
        out.push(' ');
        out.push_str(s);
    }
    out.to_ascii_lowercase()
}

/// The lines that contain `needle` (ASCII case-insensitive), with their
/// ancestors, each once, in order. Indexes into `lines`.
pub fn find(lines: &[Line], needle: &str) -> Vec<usize> {
    let needle = needle.to_ascii_lowercase();
    let mut keep = vec![false; lines.len()];
    for (i, l) in lines.iter().enumerate() {
        if !words(l).contains(&needle) {
            continue;
        }
        keep[i] = true;
        let mut depth = l.depth;
        for j in (0..i).rev() {
            if depth == 0 {
                break;
            }
            if lines[j].depth < depth {
                keep[j] = true;
                depth = lines[j].depth;
            }
        }
    }
    (0..lines.len()).filter(|i| keep[*i]).collect()
}

/// Limits that follow from the result cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caps {
    /// View lines in one result.
    pub lines: usize,
    /// The long edge of a picture, in pixels.
    pub long_edge: u32,
    /// The cap itself, in bytes.
    pub bytes: usize,
}

impl Caps {
    /// Under 4,096 bytes: 60 lines, long edge 768. Under 12,288: 250 and
    /// 1280. Else 500 and 1280. `None` counts as 8,192.
    pub fn of(result_cap: Option<usize>) -> Caps {
        let bytes = result_cap.unwrap_or(8_192);
        let (lines, long_edge) = match bytes {
            b if b < 4_096 => (60, super::geometry::LONG_EDGE_SMALL),
            b if b < 12_288 => (250, super::geometry::LONG_EDGE),
            _ => (500, super::geometry::LONG_EDGE),
        };
        Caps {
            lines,
            long_edge,
            bytes,
        }
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The refusal report: what a confining backend kept a command from doing,
//! as lines after the first line of the result and as meta. A backend
//! that observes its refusals reports them; otherwise the tool infers one
//! from a failed command's output. The exit code, outcome and output are
//! never changed.

use harness_core::safe::one_line;
use harness_core::Value;

/// The most refusals kept for one call.
pub const REFUSED_MAX: usize = 8;
/// The most refusal lines the result shows.
pub const REFUSED_SHOWN: usize = 3;
/// How much of the output's end is searched for an inferred refusal.
pub const TAIL: usize = 4_096;
/// The longest line kept, in characters.
pub const LINE_MAX: usize = 200;

/// What was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Reading a place.
    Read,
    /// Writing a place.
    Write,
    /// Reaching the network.
    Network,
}

impl Op {
    /// Its word.
    pub fn as_str(self) -> &'static str {
        match self {
            Op::Read => "read",
            Op::Write => "write",
            Op::Network => "network",
        }
    }
}

/// How the refusal is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The backend saw it.
    Observed,
    /// The tool read it from the output.
    Inferred,
}

/// One thing a command was kept from doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    /// What was refused, when the backend knows.
    pub op: Option<Op>,
    /// The place or host, when the backend knows.
    pub target: Option<String>,
    /// The line that says so.
    pub line: String,
    /// How it is known.
    pub source: Source,
}

impl Refused {
    /// A refusal the backend saw.
    pub fn observed(op: Op, target: impl Into<String>, line: impl Into<String>) -> Self {
        Self {
            op: Some(op),
            target: Some(target.into()),
            line: line.into(),
            source: Source::Observed,
        }
    }
}

const WORDS: &[&str] = &[
    "operation not permitted",
    "permission denied",
    "read-only file system",
];

/// A refusal read from the end of a failed command's output: `None` for a
/// command that ended well, could not start, or was not found.
pub fn infer(exit: Option<i32>, output: &str) -> Option<Refused> {
    match exit {
        None | Some(0 | 2 | 126 | 127) => return None,
        _ => {}
    }
    let mut from = output.len().saturating_sub(TAIL);
    while !output.is_char_boundary(from) {
        from += 1;
    }
    let tail = &output[from..];
    let line = tail.lines().find(|l| {
        let l = l.to_lowercase();
        WORDS.iter().any(|w| l.contains(w))
    })?;
    Some(Refused {
        op: None,
        target: None,
        line: one_line(line, LINE_MAX),
        source: Source::Inferred,
    })
}

/// The first [`REFUSED_MAX`] of what the backend reported, each line made
/// one line, and how many it reported in all.
pub fn keep(all: Vec<Refused>) -> (Vec<Refused>, usize) {
    let total = all.len();
    let kept = all
        .into_iter()
        .take(REFUSED_MAX)
        .map(|mut r| {
            r.line = one_line(&r.line, LINE_MAX);
            r
        })
        .collect();
    (kept, total)
}

/// The lines the result shows for `kept`, out of `total` reported.
pub fn lines(kept: &[Refused], total: usize) -> Vec<String> {
    let mut out: Vec<String> = kept
        .iter()
        .take(REFUSED_SHOWN)
        .map(|r| match (r.source, r.op, &r.target) {
            (Source::Observed, Some(op), Some(t)) => {
                format!("The sandbox refused: {} {t}", op.as_str())
            }
            (Source::Observed, ..) => format!("The sandbox refused: {}", r.line),
            (Source::Inferred, ..) => {
                format!("The sandbox may have refused something: {}", r.line)
            }
        })
        .collect();
    let shown = out.len();
    if total > shown && kept.len() > shown {
        out.push(format!("and {} more", total - shown));
    }
    out
}

/// The result text with the lines after its first line.
pub fn insert(text: &str, lines: &[String]) -> String {
    if lines.is_empty() {
        return text.to_owned();
    }
    let (first, rest) = match text.split_once('\n') {
        Some((f, r)) => (f, Some(r)),
        None => (text, None),
    };
    let mut out = format!("{first}\n{}", lines.join("\n"));
    if let Some(rest) = rest {
        out.push('\n');
        out.push_str(rest);
    }
    out
}

/// The meta array: absent fields are left out.
pub fn meta(kept: &[Refused]) -> Value {
    Value::Array(
        kept.iter()
            .map(|r| {
                let mut fields = Vec::new();
                if let Some(op) = r.op {
                    fields.push(("op", Value::from(op.as_str())));
                }
                if let Some(t) = &r.target {
                    fields.push(("target", Value::from(t.as_str())));
                }
                fields.push(("line", Value::from(r.line.as_str())));
                let source = match r.source {
                    Source::Observed => "observed",
                    Source::Inferred => "inferred",
                };
                fields.push(("source", Value::from(source)));
                Value::object(fields)
            })
            .collect(),
    )
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The header of a `SKILL.md`: reading it, and checking it against every
//! rule of the open skill format (R16). The format is adopted without
//! changes: `name` and `description`, and the optional `license`,
//! `compatibility`, `metadata` and `allowed-tools`. `allowed-tools` is read
//! only as a list of what the skill says it needs. It never approves
//! anything: nothing in a header reaches policy, grants, budgets or the
//! offered tools.

use crate::reader::{self, Node};
use crate::store::Root;
use harness_core::skills::{name_problems, NameProblem};
use std::collections::BTreeMap;

/// The largest header the reader takes, in bytes.
pub const MAX_HEADER_BYTES: usize = 16 * 1024;
/// The longest description, in characters.
pub const MAX_DESCRIPTION_CHARS: usize = 1024;
/// The longest compatibility note, in characters.
pub const MAX_COMPATIBILITY_CHARS: usize = 500;
/// The fields the format allows.
pub const ALLOWED_FIELDS: &[&str] = &[
    "name",
    "description",
    "license",
    "allowed-tools",
    "metadata",
    "compatibility",
];

/// Why a header could not be read at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HeaderError {
    /// The file does not start with a `---` line.
    Missing,
    /// No closing `---` line.
    Unclosed,
    /// The header is over [`MAX_HEADER_BYTES`].
    TooLarge,
    /// The header is not a mapping of keys to values.
    NotAMapping,
    /// A line the reader does not take.
    Syntax {
        /// The line inside the header, from 1.
        line: usize,
        /// What is wrong with it.
        message: String,
    },
}

impl std::fmt::Display for HeaderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HeaderError::Missing => {
                f.write_str("SKILL.md must start with a header between --- lines")
            }
            HeaderError::Unclosed => f.write_str("the header is not closed with a --- line"),
            HeaderError::TooLarge => f.write_str("the header is over 16 KiB"),
            HeaderError::NotAMapping => {
                f.write_str("the header must be a mapping of keys to values")
            }
            HeaderError::Syntax { line, message } => write!(f, "header line {line}: {message}"),
        }
    }
}

/// One rule of the format a header breaks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Fields the format does not have.
    UnexpectedFields(Vec<String>),
    /// A required field is not there.
    Missing(&'static str),
    /// A field that must be text is a mapping, or the other way round.
    WrongKind(&'static str),
    /// The name breaks the name rule.
    Name(NameProblem),
    /// The name is a root's name, which a preset's `[skills] use` reads as
    /// the root and never as a skill.
    ReservedName,
    /// The name is not the skill folder's name.
    FolderMismatch,
    /// The description is empty.
    EmptyDescription,
    /// The description is over [`MAX_DESCRIPTION_CHARS`].
    DescriptionTooLong,
    /// The compatibility note is empty.
    EmptyCompatibility,
    /// The compatibility note is over [`MAX_COMPATIBILITY_CHARS`].
    CompatibilityTooLong,
}

impl Problem {
    /// The problem in words.
    pub fn message(&self) -> String {
        match self {
            Problem::UnexpectedFields(f) => format!("unexpected fields: {}", f.join(", ")),
            Problem::Missing(f) => format!("the required field `{f}` is missing"),
            Problem::WrongKind(f) => format!("the field `{f}` has the wrong kind of value"),
            Problem::Name(p) => p.message().to_owned(),
            Problem::ReservedName => {
                "the name is a skill root's name: bundled, app or personal".to_owned()
            }
            Problem::FolderMismatch => "the name must match the skill's folder".to_owned(),
            Problem::EmptyDescription => "the description is empty".to_owned(),
            Problem::DescriptionTooLong => "the description is over 1024 characters".to_owned(),
            Problem::EmptyCompatibility => "the compatibility note is empty".to_owned(),
            Problem::CompatibilityTooLong => {
                "the compatibility note is over 500 characters".to_owned()
            }
        }
    }
}

/// A header as read. Text values are trimmed; nothing is checked yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Header {
    /// `name`.
    pub name: Option<String>,
    /// `description`.
    pub description: Option<String>,
    /// `license`.
    pub license: Option<String>,
    /// `compatibility`.
    pub compatibility: Option<String>,
    /// `allowed-tools`, as written. Data only: it approves nothing.
    pub allowed_tools: Option<String>,
    /// `metadata`: text keys to text values.
    pub metadata: BTreeMap<String, String>,
    /// Fields the format does not have, in the file's order.
    pub unexpected: Vec<String>,
    /// Known fields whose value was the wrong kind.
    pub wrong_kind: Vec<&'static str>,
}

/// A `SKILL.md` split into its header and its instructions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document<'a> {
    /// The header.
    pub header: Header,
    /// The instructions: everything after the header, trimmed.
    pub body: &'a str,
}

/// The header's text and the body, without reading the header's lines.
/// The first line must be `---`; the header ends at the next `---` line.
/// Neither is indented: an indented `---` inside a block of text is text.
pub fn split(document: &str) -> Result<(&str, &str), HeaderError> {
    let text = document.strip_prefix('\u{feff}').unwrap_or(document);
    let mut rest = text;
    let mut first = true;
    let mut start = 0;
    let mut offset = 0;
    while !rest.is_empty() {
        let end = rest.find('\n').map_or(rest.len(), |i| i + 1);
        let line = &rest[..end];
        if first {
            if line.trim_end() != "---" {
                return Err(HeaderError::Missing);
            }
            first = false;
            start = offset + end;
        } else if line.trim_end() == "---" {
            return Ok((&text[start..offset], text[offset + end..].trim()));
        } else if offset + end - start > MAX_HEADER_BYTES {
            return Err(HeaderError::TooLarge);
        }
        offset += end;
        rest = &rest[end..];
    }
    Err(if first {
        HeaderError::Missing
    } else {
        HeaderError::Unclosed
    })
}

/// Read a `SKILL.md`: its header, and where its instructions start.
pub fn read(document: &str) -> Result<Document<'_>, HeaderError> {
    let (head, body) = split(document)?;
    let mut header = Header::default();
    for (key, node) in reader::read(head)? {
        let slot = match key.as_str() {
            "name" => Some(("name", &mut header.name)),
            "description" => Some(("description", &mut header.description)),
            "license" => Some(("license", &mut header.license)),
            "compatibility" => Some(("compatibility", &mut header.compatibility)),
            "allowed-tools" => Some(("allowed-tools", &mut header.allowed_tools)),
            _ => None,
        };
        match (slot, node) {
            (Some((_, slot)), Node::Text(t)) => *slot = Some(t.trim().to_owned()),
            (Some((field, _)), Node::Map(_)) => header.wrong_kind.push(field),
            (None, Node::Map(pairs)) if key == "metadata" => {
                header.metadata = pairs
                    .into_iter()
                    .map(|(k, v)| (k, v.trim().to_owned()))
                    .collect();
            }
            // An empty `metadata:` is an empty mapping.
            (None, Node::Text(t)) if key == "metadata" => {
                if !t.trim().is_empty() {
                    header.wrong_kind.push("metadata");
                }
            }
            (None, _) => header.unexpected.push(key),
        }
    }
    Ok(Document { header, body })
}

impl Header {
    /// Every rule of the format this header breaks; empty when it is
    /// valid. `folder` is the skill folder's name, which the name must
    /// match; `None` skips that one rule.
    pub fn problems(&self, folder: Option<&str>) -> Vec<Problem> {
        let mut out = Vec::new();
        if !self.unexpected.is_empty() {
            let mut fields = self.unexpected.clone();
            fields.sort();
            out.push(Problem::UnexpectedFields(fields));
        }
        out.extend(self.wrong_kind.iter().map(|f| Problem::WrongKind(f)));
        match &self.name {
            None if self.wrong_kind.contains(&"name") => {}
            None => out.push(Problem::Missing("name")),
            Some(name) => {
                out.extend(name_problems(name).into_iter().map(Problem::Name));
                if Root::parse(name).is_some() {
                    out.push(Problem::ReservedName);
                }
                if folder.is_some_and(|f| f != name) && !name.is_empty() {
                    out.push(Problem::FolderMismatch);
                }
            }
        }
        match &self.description {
            None if self.wrong_kind.contains(&"description") => {}
            None => out.push(Problem::Missing("description")),
            Some(d) if d.is_empty() => out.push(Problem::EmptyDescription),
            Some(d) if d.chars().count() > MAX_DESCRIPTION_CHARS => {
                out.push(Problem::DescriptionTooLong);
            }
            Some(_) => {}
        }
        match &self.compatibility {
            Some(c) if c.is_empty() => out.push(Problem::EmptyCompatibility),
            Some(c) if c.chars().count() > MAX_COMPATIBILITY_CHARS => {
                out.push(Problem::CompatibilityTooLong);
            }
            _ => {}
        }
        out
    }

    /// A metadata value, when the key is there and not empty.
    pub fn meta(&self, key: &str) -> Option<&str> {
        self.metadata
            .get(key)
            .map(String::as_str)
            .filter(|v| !v.is_empty())
    }
}

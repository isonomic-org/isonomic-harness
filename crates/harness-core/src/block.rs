// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Content blocks: the parts of user input, model replies and tool results.

use crate::ids::{BlobId, MemoryId};
use crate::value::Value;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

/// One block of content. Unknown block types from a newer revision
/// deserialize as [`Block::Unknown`] and render generically.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    /// Plain text (Markdown for model replies).
    Text {
        /// The text.
        text: String,
    },
    /// Model reasoning, shown apart from the answer and never sent back to
    /// the model.
    Reasoning {
        /// The reasoning text.
        text: String,
        /// How long the model reasoned.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        elapsed_ms: Option<u64>,
    },
    /// A file the person attached.
    Attachment(Attachment),
    /// A mention of a file, connection, tool or other item in scope.
    Mention {
        /// What kind of item, such as `file` or `connection`.
        target: String,
        /// The item's id.
        id: String,
        /// The label shown.
        label: String,
    },
    /// Structured data, typically in a tool result.
    Json {
        /// The data.
        value: Value,
    },
    /// A reference to a memory revision. The text stays in the memory store
    /// and is resolved when a request is built, so deleting a memory really
    /// removes it.
    MemoryRef(MemoryRef),
    /// A skill the person started with their message (revision 9).
    Skill(SkillBlock),
    /// A block type from a newer schema revision.
    #[serde(untagged)]
    Unknown(UnknownBlock),
}

impl Block {
    /// A text block.
    pub fn text(text: impl Into<String>) -> Self {
        Block::Text { text: text.into() }
    }
}

/// An attachment. Its extracted text is in the log, so a request that
/// included it can be rebuilt from the log alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    /// The file in the blob store.
    pub blob: BlobId,
    /// The file name.
    pub name: String,
    /// The media type, such as `text/markdown`.
    pub media_type: String,
    /// The file size.
    pub bytes: u64,
    /// The text extracted from it, when the model sees it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// A picture's width in pixels, as the window or the engine measured
    /// it. Revision 11.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// A picture's height in pixels. Revision 11.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

/// A memory revision, by reference (id, revision, salted hash).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryRef {
    /// The memory.
    pub id: MemoryId,
    /// Its revision, from 1.
    pub revision: u32,
    /// The revision's salted hash: SHA-256 over its random salt and its
    /// text, in lowercase hex. Deleting the revision deletes the salt, so a
    /// hash left in a log can't confirm a guess at the deleted text.
    pub hash: String,
}

/// A skill the person started with their message: part 1 of its text,
/// exactly as `skill_view` returns it. It is not the person's words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillBlock {
    /// The skill's name.
    pub name: String,
    /// Its root: `bundled`, `app` or `personal`.
    pub root: String,
    /// Its hash when it was read.
    pub hash: String,
    /// The part shown, always 1.
    pub part: u32,
    /// How many parts it has.
    pub parts: u32,
    /// Exactly what `skill_view` returns for part 1.
    pub text: String,
}

/// The longest attachment text, in bytes, that is put into a request whole.
pub const ATTACH_INLINE: usize = 2_048;

/// What the model reads for an attachment: a picture's one line
/// ([`crate::attach::image_line`]); otherwise its text when that is at most
/// [`ATTACH_INLINE`] bytes, or one line that names it in the session's
/// `Attachments` folder. An attachment with no text gives "". The name is
/// the one [`attachment_names`] gives it among the session's attachments.
pub fn attachment_line(name: &str, a: &Attachment) -> String {
    if crate::attach::is_image(&a.media_type) {
        return crate::attach::picture_line(name, a);
    }
    let Some(text) = &a.text else {
        return String::new();
    };
    if text.len() <= ATTACH_INLINE {
        return text.clone();
    }
    use crate::kits::file_kinds::{kind_of, Kind};
    let kind = match kind_of(&a.name) {
        _ if a.media_type.starts_with("text/") => "text",
        Kind::Document(word) => word,
        Kind::Notebook => "notebook",
        _ => "file",
    };
    format!(
        "Attached: Attachments/{name} ({kind}, {} bytes). Read it with read_file.",
        a.bytes
    )
}

/// [`attachment_line`] for an attachment alone in its session.
pub fn attachment_text(a: &Attachment) -> String {
    attachment_line(&attachment_names(&[a])[0], a)
}

/// The name each attachment has in the session's `Attachments` folder, in
/// log order: its own name with `/`, `\` and control characters replaced
/// by `_`; the `n`th (from 2) with the same name, compared without ASCII
/// case, gets ` (n)` appended.
pub fn attachment_names(all: &[&Attachment]) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    all.iter()
        .map(|a| {
            let clean: String = a
                .name
                .chars()
                .map(|c| match c {
                    '/' | '\\' => '_',
                    c if c.is_control() => '_',
                    c => c,
                })
                .collect();
            let clean = if clean.is_empty() { "_".into() } else { clean };
            let n = 1 + seen
                .iter()
                .filter(|s| s.eq_ignore_ascii_case(&clean))
                .count();
            seen.push(clean.clone());
            match n {
                1 => clean,
                n => format!("{clean} ({n})"),
            }
        })
        .collect()
}

/// The block type names schema v1 defines, in the order of its schema.
pub const BLOCK_TYPES: &[&str] = &[
    "text",
    "reasoning",
    "attachment",
    "mention",
    "json",
    "memory_ref",
    "skill",
];

/// A block whose type this build does not know.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UnknownBlock {
    /// The block's type name.
    #[serde(rename = "type")]
    pub kind: UnknownBlockType,
    /// Its other fields.
    #[serde(flatten)]
    pub fields: BTreeMap<String, Value>,
}

/// The type name of an unknown block. Deserializing one fails for a known
/// name, so a malformed known block is an error, never "unknown".
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct UnknownBlockType(pub String);

impl<'de> Deserialize<'de> for UnknownBlockType {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let name = String::deserialize(d)?;
        if BLOCK_TYPES.contains(&name.as_str()) {
            return Err(serde::de::Error::custom(format!(
                "malformed {name:?} block"
            )));
        }
        Ok(Self(name))
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kit tool specs, beside the display specs (`docs/kits.md`). A spec is
//! everything the model and the offer rule see: a flat input of at most four
//! fields, a one-line description, the effects, how it runs, the scope kind
//! it acts on, whether it is a core tool, and the revision that added it.
//! The tools themselves live in harness-toolkit.

pub mod agents;
pub mod computer;
pub mod connectors;
pub mod documents;
pub mod file_kinds;
pub mod files_errors;
pub mod media;
pub mod memory;
mod punycode;
pub mod runtime;
pub mod sites;
pub mod speech;
pub mod web;

pub use computer::{computer_errors, ACTING, COMPUTER_SPECS, SCREEN_NAMES};
pub use connectors::{connection_errors, CONNECTION_SPECS};
pub use documents::{documents_errors, DOCUMENTS_SPECS};
pub use media::{media_errors, notify_errors, MEDIA_SPECS};
pub use runtime::{runtime_spec_bytes, tool_errors, PlainSpec, RESERVED, RUNTIME_SPECS};
pub use web::{browser_errors, web_errors, BROWSER_SPECS, WEB_SPECS};

use crate::kinds::{Concurrency, Effect, ScopeKind, ToolKind};
use crate::offer::KitMember;
use crate::payload::ToolSpec;
use crate::value::Value;

/// One input field. Inputs are flat: strings, whole numbers and booleans.
#[derive(Clone, Copy, Debug)]
pub struct KitField {
    /// Its name.
    pub name: &'static str,
    /// `string`, `integer`, `number` or `boolean`.
    pub kind: &'static str,
    /// What the model puts there, short.
    pub description: &'static str,
    /// Whether the call must give it.
    pub required: bool,
}

/// A kit tool as specified.
#[derive(Clone, Debug)]
pub struct KitSpec {
    /// One of [`crate::offer::KITS`].
    pub kit: &'static str,
    /// The name the model calls.
    pub name: &'static str,
    /// One line, at most 140 characters.
    pub description: &'static str,
    /// At most four fields.
    pub fields: &'static [KitField],
    /// What it can do.
    pub effects: &'static [Effect],
    /// How it runs beside other calls.
    pub concurrency: Concurrency,
    /// What it acts on.
    pub scope: ScopeKind,
    /// Admitted before the kit's other tools.
    pub core: bool,
    /// The schema revision that added it.
    pub since_revision: u32,
}

impl KitSpec {
    /// The spec as offered to the model.
    pub fn tool_spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.into(),
            description: self.description.into(),
            input_schema: flat_schema(self.fields),
            kind: ToolKind::Engine,
            effects: self.effects.to_vec(),
            concurrency: self.concurrency.clone(),
            scope: Some(self.scope.clone()),
        }
    }

    /// Its place in the offer rule.
    pub fn member(&self) -> KitMember {
        KitMember {
            kit: self.kit,
            core: self.core,
        }
    }
}

/// The input schema of flat fields: an object with each field's type and
/// description, and the required ones listed.
pub(crate) fn flat_schema(fields: &[KitField]) -> Value {
    let props = fields.iter().map(|f| {
        let field = Value::object([
            ("type", Value::from(f.kind)),
            ("description", Value::from(f.description)),
        ]);
        (f.name, field)
    });
    let required: Vec<&str> = fields
        .iter()
        .filter(|f| f.required)
        .map(|f| f.name)
        .collect();
    Value::object([
        ("type", Value::from("object")),
        ("properties", Value::object(props)),
        ("required", Value::from(required)),
    ])
}

pub(crate) const fn field(
    name: &'static str,
    kind: &'static str,
    description: &'static str,
    required: bool,
) -> KitField {
    KitField {
        name,
        kind,
        description,
        required,
    }
}

const PATH: KitField = field("path", "string", "Like Design/notes.md", true);
const READ: &[Effect] = &[Effect::ReadsPrivateData];
const READ_IN: &[Effect] = &[Effect::ReadsPrivateData, Effect::IngestsUntrustedContent];
const CHANGE: &[Effect] = &[Effect::ModifiesData];
/// A change whose results and refusals show the file's lines.
const CHANGE_READ: &[Effect] = &[
    Effect::ModifiesData,
    Effect::ReadsPrivateData,
    Effect::IngestsUntrustedContent,
];

const fn files(
    name: &'static str,
    description: &'static str,
    fields: &'static [KitField],
    effects: &'static [Effect],
    core: bool,
) -> KitSpec {
    KitSpec {
        kit: "files",
        name,
        description,
        fields,
        effects,
        concurrency: if core {
            Concurrency::Parallel
        } else {
            Concurrency::Serial
        },
        scope: ScopeKind::Folder,
        core,
        since_revision: 1,
    }
}

/// The files kit, in a fixed order: the three read tools (core), then the
/// four that change files, then the undo (`docs/kits-files.md`).
pub const FILES_SPECS: &[KitSpec] = &[
    files(
        "list_dir",
        "List a folder, one line per entry with size and date. An empty path lists the linked folders.",
        &[
            field(
                "path",
                "string",
                "Folder like Design/icons, or empty",
                true,
            ),
            field("after", "string", "Continue after this name", false),
            field("depth", "integer", "Levels to show, 1 to 3", false),
        ],
        READ,
        true,
    ),
    files(
        "read_file",
        "Read a text file or a document as text, as much as fits. The header says where to go on.",
        &[
            PATH,
            field("from_line", "integer", "First line; -N for the last N", false),
            field("lines", "integer", "Most lines to show", false),
        ],
        READ_IN,
        true,
    ),
    files(
        "search_files",
        "Find files by name or wildcard, or lines by text or pattern, under a folder.",
        &[
            field("path", "string", "Folder or file; may end *.md", true),
            field("query", "string", "What to find", true),
            field("in", "string", "names, text or regex", false),
            field("after", "string", "From the last result", false),
        ],
        READ_IN,
        true,
    ),
    files(
        "write_file",
        "Create or replace a text file with the whole text, or add text to its end.",
        &[
            PATH,
            field("text", "string", "Whole new text, or text to add", true),
            field("append", "boolean", "Add to the end", false),
        ],
        CHANGE,
        false,
    ),
    files(
        "edit_file",
        "Replace one place in a text file. find must match one place; if not, give more lines.",
        &[
            field("path", "string", "Like Design/a.md", true),
            field("find", "string", "Text from the file", true),
            field("replace", "string", "The new text", true),
            field("all", "boolean", "Every exact match", false),
        ],
        CHANGE_READ,
        false,
    ),
    files(
        "move_path",
        "Move or rename a file or folder inside one linked folder. Never replaces what is there.",
        &[
            field("from", "string", "What to move, like Design/old.md", true),
            field("to", "string", "Where it goes, like Design/new.md", true),
        ],
        CHANGE,
        false,
    ),
    files(
        "trash_path",
        "Move a file or folder to the Trash, where the person can get it back.",
        &[PATH],
        CHANGE,
        false,
    ),
    files(
        "undo_change",
        "Undo a change this chat made to a file or folder: the latest one at path, or the latest of all if path is empty.",
        &[field(
            "path",
            "string",
            "Like Design/notes.md; empty: the latest",
            true,
        )],
        CHANGE,
        false,
    ),
];

/// A kit spec by tool name.
pub fn kit_spec(name: &str) -> Option<&'static KitSpec> {
    FILES_SPECS
        .iter()
        .chain(WEB_SPECS)
        .chain(BROWSER_SPECS)
        .chain(crate::shell::SHELL_SPECS)
        .chain(memory::MEMORY_SPECS)
        .chain(agents::AGENTS_SPECS)
        .chain(MEDIA_SPECS)
        .chain(DOCUMENTS_SPECS)
        .chain(COMPUTER_SPECS)
        .chain(speech::SPEECH_SPECS)
        .find(|s| s.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specs_are_flat_short_and_scoped() {
        assert_eq!(FILES_SPECS.len(), 8);
        for s in FILES_SPECS {
            assert!(s.fields.len() <= 4, "{}", s.name);
            assert!(s.description.chars().count() <= 140, "{}", s.name);
            for f in s.fields {
                assert!(["string", "integer", "boolean"].contains(&f.kind));
                assert!(f.description.chars().count() <= 40, "{}.{}", s.name, f.name);
            }
            let t = s.tool_spec();
            assert_eq!(t.scope, Some(ScopeKind::Folder));
            assert_eq!(kit_spec(s.name).map(|k| k.name), Some(s.name));
        }
        let core: Vec<&str> = FILES_SPECS
            .iter()
            .filter(|s| s.core)
            .map(|s| s.name)
            .collect();
        assert_eq!(core, ["list_dir", "read_file", "search_files"]);
    }

    // T-FIL-15-3
    #[test]
    fn edit_file_spec_carries_the_read_effects() {
        let spec = kit_spec("edit_file").unwrap();
        assert_eq!(
            spec.effects,
            [
                Effect::ModifiesData,
                Effect::ReadsPrivateData,
                Effect::IngestsUntrustedContent
            ]
        );
        let names: Vec<&str> = spec.fields.iter().map(|f| f.name).collect();
        assert_eq!(names, ["path", "find", "replace", "all"]);
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `documents` kit (`docs/kits-documents.md`): `present_files` hands
//! finished files to the person, `artifact_write` keeps a titled document
//! beside the chat, `doc_convert` converts a document into a new file.
//! Also the tables the tools and the window share: document families and
//! the formats each converts to, artifact kinds and how a window shows an
//! artifact.

use super::{field, KitSpec};
use crate::kinds::{Concurrency, Effect, ScopeKind};

/// The tools of the `documents` kit, in offer order.
pub const DOCUMENTS_SPECS: &[KitSpec] = &[
    KitSpec {
        kit: "documents",
        name: "present_files",
        description:
            "Hand finished files to the person as cards at the end of the turn. For final results only.",
        fields: &[
            field("paths", "string", "1 to 8 file paths, one per line", true),
            field("note", "string", "One line for the person", false),
        ],
        effects: &[Effect::ReadsPrivateData],
        concurrency: Concurrency::Serial,
        scope: ScopeKind::Folder,
        core: false,
        since_revision: 11,
    },
    KitSpec {
        kit: "documents",
        name: "artifact_write",
        description:
            "Create or update a titled document shown beside the chat. It is not a file.",
        fields: &[
            field("title", "string", "A title", true),
            field("kind", "string", "markdown, text, csv, html, svg", true),
            field("text", "string", "The whole text", true),
            field("artifact", "string", "Id to update, if any", false),
        ],
        effects: &[],
        concurrency: Concurrency::Serial,
        scope: ScopeKind::Session,
        core: false,
        since_revision: 11,
    },
    KitSpec {
        kit: "documents",
        name: "doc_convert",
        description: "Convert a document to pdf, docx, odt, txt, md, xlsx, ods or csv. \
Writes a new file beside it and never replaces one.",
        fields: &[
            field(
                "path",
                "string",
                "The source file, like Design/notes.md",
                true,
            ),
            field("to", "string", "Target format, like pdf", true),
            field("sheet", "string", "Worksheet name, for csv only", false),
        ],
        effects: &[Effect::ReadsPrivateData, Effect::ModifiesData],
        concurrency: Concurrency::Serial,
        scope: ScopeKind::Folder,
        core: false,
        since_revision: 11,
    },
];

/// The scope id of `artifact_write`: the session's own store.
pub const ARTIFACTS_SCOPE: &str = "artifacts";

/// Tools that declare no effect yet change what the person sees:
/// plan mode refuses them and a helper is never given them.
pub const QUIET_CHANGES: &[&str] = &["artifact_write", "notify"];

/// A document family, by file extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// `md`, `txt`, `html`.
    Plain,
    /// `docx`, `odt`, `rtf`.
    Text,
    /// `xlsx`, `ods`.
    Sheet,
    /// `csv`.
    Csv,
    /// `pptx`, `odp`.
    Slides,
    /// `pdf`.
    Pdf,
}

const FAMILIES: &[(Family, &[&str], &[&str])] = &[
    (
        Family::Plain,
        &["md", "txt", "html"],
        &["pdf", "docx", "odt"],
    ),
    (
        Family::Text,
        &["docx", "odt", "rtf"],
        &["pdf", "docx", "odt", "txt", "md"],
    ),
    (
        Family::Sheet,
        &["xlsx", "ods"],
        &["pdf", "xlsx", "ods", "csv"],
    ),
    (Family::Csv, &["csv"], &["xlsx", "ods"]),
    (Family::Slides, &["pptx", "odp"], &["pdf", "pptx", "odp"]),
    (Family::Pdf, &["pdf"], &[]),
];

/// The family of a file name, or `None` for any other extension.
pub fn family_of(name: &str) -> Option<Family> {
    let ext = super::file_kinds::extension(name)?;
    let row = FAMILIES
        .iter()
        .find(|(_, exts, _)| exts.contains(&ext.as_str()));
    row.map(|(f, _, _)| *f)
}

/// The formats a source can become; `Err(documents_errors::BAD_PAIR)` for
/// a pdf or an unknown family.
pub fn allowed_targets(name: &str) -> Result<&'static [&'static str], &'static str> {
    let family = family_of(name).ok_or(documents_errors::BAD_PAIR)?;
    let row = FAMILIES.iter().find(|(f, _, _)| *f == family);
    match row.map(|(_, _, targets)| *targets) {
        Some(targets) if !targets.is_empty() => Ok(targets),
        _ => Err(documents_errors::BAD_PAIR),
    }
}

/// The artifact kinds and their media types.
const ARTIFACT_KINDS: &[(&str, &str)] = &[
    ("markdown", "text/markdown"),
    ("text", "text/plain"),
    ("csv", "text/csv"),
    ("html", "text/html"),
    ("svg", "image/svg+xml"),
];

/// The media type of an artifact kind; `Err(documents_errors::BAD_KIND)`
/// otherwise.
pub fn media_type_of(kind: &str) -> Result<&'static str, &'static str> {
    let row = ARTIFACT_KINDS.iter().find(|(k, _)| *k == kind);
    row.map(|(_, m)| *m).ok_or(documents_errors::BAD_KIND)
}

/// How the window may show an artifact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderMode {
    /// Rendered as formatted text.
    Rendered,
    /// As a table.
    Table,
    /// As a picture.
    Picture,
    /// As its source text, never run or loaded.
    Source,
}

/// `text/markdown` rendered, `text/csv` a table, `image/*` a picture,
/// everything else (`text/html` included) its source.
pub fn render_mode(media_type: &str) -> RenderMode {
    match media_type {
        "text/markdown" => RenderMode::Rendered,
        "text/csv" => RenderMode::Table,
        m if m.starts_with("image/") => RenderMode::Picture,
        _ => RenderMode::Source,
    }
}

/// The codes of the documents kit.
pub mod documents_errors {
    /// Too many paths, files a turn, documents or versions.
    pub const TOO_MANY: &str = "documents.too_many";
    /// A presented path is a folder.
    pub const NOT_FILE: &str = "documents.not_file";
    /// Not an artifact kind.
    pub const BAD_KIND: &str = "documents.bad_kind";
    /// Over a size limit.
    pub const TOO_LARGE: &str = "documents.too_large";
    /// A version would change its artifact's kind.
    pub const KIND_CHANGED: &str = "documents.kind_changed";
    /// The source does not convert to that format.
    pub const BAD_PAIR: &str = "documents.bad_pair";
    /// A workbook of several sheets needs a sheet name.
    pub const SHEET_NEEDED: &str = "documents.sheet_needed";
    /// No sheet of that name.
    pub const NO_SHEET: &str = "documents.no_sheet";
    /// No document converter on this device.
    pub const NO_WORKER: &str = "documents.no_worker";
    /// The converter failed.
    pub const FAILED: &str = "documents.failed";
    /// The conversion took over 120 s.
    pub const TIMEOUT: &str = "documents.timeout";
    /// Every free name for the new file is taken.
    pub const NO_NAME: &str = "documents.no_name";
    /// The artifact store failed.
    pub const NO_STORE: &str = "documents.no_store";
    /// A field is out of its limits.
    pub const BAD_INPUT: &str = "documents.bad_input";
    /// Every code above.
    pub const ALL: &[&str] = &[
        TOO_MANY,
        NOT_FILE,
        BAD_KIND,
        TOO_LARGE,
        KIND_CHANGED,
        BAD_PAIR,
        SHEET_NEEDED,
        NO_SHEET,
        NO_WORKER,
        FAILED,
        TIMEOUT,
        NO_NAME,
        NO_STORE,
        BAD_INPUT,
    ];
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kits::media::MEDIA_SPECS;
    use crate::kits::KitField;
    use crate::offer::bytes::spec_bytes;

    /// The limits a kit spec of this package keeps.
    fn obeys(name: &str, description: &str, fields: &[KitField], bytes: usize) -> bool {
        description.chars().count() <= 140
            && fields.len() <= 4
            && fields.iter().all(|f| f.description.chars().count() <= 40)
            && bytes <= 400
            && !name.is_empty()
    }

    // T-KIT-01-4
    #[test]
    fn new_kit_specs_obey_the_spec_rules() {
        let all: Vec<_> = MEDIA_SPECS.iter().chain(DOCUMENTS_SPECS).collect();
        let names: Vec<&str> = all.iter().map(|s| s.name).collect();
        assert_eq!(
            names,
            [
                "image_read",
                "present_files",
                "artifact_write",
                "doc_convert"
            ]
        );
        let sizes: Vec<usize> = all.iter().map(|s| spec_bytes(&s.tool_spec())).collect();
        assert_eq!(sizes, [305, 295, 400, 397]);
        for (s, bytes) in all.iter().zip(&sizes) {
            assert!(obeys(s.name, s.description, s.fields, *bytes), "{}", s.name);
            assert_eq!(s.since_revision, 11);
            assert!(!s.core);
        }
        // The check fails one byte over.
        let s = &DOCUMENTS_SPECS[1];
        assert!(!obeys(s.name, s.description, s.fields, 401));
    }

    // T-KIT-10-1
    #[test]
    fn artifact_kinds_map_to_media_types() {
        let kinds = ["markdown", "text", "csv", "html", "svg"];
        let types: Vec<_> = kinds.iter().map(|k| media_type_of(k).unwrap()).collect();
        assert_eq!(
            types,
            [
                "text/markdown",
                "text/plain",
                "text/csv",
                "text/html",
                "image/svg+xml"
            ]
        );
        assert_eq!(media_type_of("pdf"), Err(documents_errors::BAD_KIND));
    }

    // T-KIT-11-1
    #[test]
    fn conversion_pairs_follow_the_family_table() {
        assert_eq!(allowed_targets("notes.md"), Ok(&["pdf", "docx", "odt"][..]));
        assert_eq!(
            allowed_targets("plan.xlsx"),
            Ok(&["pdf", "xlsx", "ods", "csv"][..])
        );
        assert_eq!(
            allowed_targets("deck.pptx"),
            Ok(&["pdf", "pptx", "odp"][..])
        );
        assert_eq!(allowed_targets("scan.pdf"), Err(documents_errors::BAD_PAIR));
        assert_eq!(allowed_targets("a.zip"), Err(documents_errors::BAD_PAIR));
        assert_eq!(family_of("A.DOCX"), Some(Family::Text));
    }

    // T-KIT-34-1
    #[test]
    fn html_artifacts_have_no_render_hint() {
        assert_eq!(render_mode("text/html"), RenderMode::Source);
        assert_eq!(render_mode("text/markdown"), RenderMode::Rendered);
        assert_eq!(render_mode("text/csv"), RenderMode::Table);
        assert_eq!(render_mode("image/svg+xml"), RenderMode::Picture);
        assert_eq!(render_mode("text/plain"), RenderMode::Source);
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a file name says a file is, by its extension (`docs/kits-files.md`).
//! The files tools refuse to read or write a picture or a binary as text,
//! read documents and notebooks as text, and check JSON after a change;
//! an attachment's request line names its kind by the same table.

/// What a file name says the file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Text: everything not below, and a name with no extension.
    Text,
    /// A JSON file: text, checked after a change.
    Json,
    /// A notebook, read as its cells.
    Notebook,
    /// A document read as text: `PDF`, `document`, `sheet` or `slides`.
    Document(&'static str),
    /// A picture, with the phrase shown: `an image`.
    Image(&'static str),
    /// Not text, with the phrase shown: `an archive`, `a media file`,
    /// `a binary file`, `a font`.
    Binary(&'static str),
}

const IMAGES: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "tiff", "tif", "heic", "heif", "ico", "icns", "psd",
];
const BINARIES: &[(&str, &[&str])] = &[
    (
        "an archive",
        &[
            "zip", "gz", "tgz", "bz2", "xz", "zst", "7z", "rar", "tar", "jar", "dmg", "iso", "pkg",
        ],
    ),
    (
        "a media file",
        &[
            "mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "mp4", "mov", "mkv", "avi", "webm",
        ],
    ),
    (
        "a binary file",
        &[
            "exe", "dll", "so", "dylib", "o", "a", "class", "pyc", "wasm", "bin", "dat", "sqlite",
            "db",
        ],
    ),
    ("a font", &["ttf", "otf", "woff", "woff2"]),
];
const DOCUMENTS: &[(&str, &[&str])] = &[
    ("PDF", &["pdf"]),
    ("document", &["docx", "doc", "odt", "rtf", "epub"]),
    ("sheet", &["xlsx", "xls", "ods"]),
    ("slides", &["pptx", "ppt", "odp"]),
];

/// Media types by extension, pictures first.
const MEDIA_TYPES: &[(&str, &str)] = &[
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("bmp", "image/bmp"),
    ("tiff", "image/tiff"),
    ("tif", "image/tiff"),
    ("heic", "image/heic"),
    ("heif", "image/heif"),
    ("pdf", "application/pdf"),
    ("md", "text/markdown"),
    ("txt", "text/plain"),
    ("csv", "text/csv"),
    ("html", "text/html"),
    ("htm", "text/html"),
    ("json", "application/json"),
    ("svg", "image/svg+xml"),
    ("zip", "application/zip"),
    ("rtf", "application/rtf"),
    (
        "docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    ),
    (
        "xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    ),
    (
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    ),
    ("odt", "application/vnd.oasis.opendocument.text"),
    ("ods", "application/vnd.oasis.opendocument.spreadsheet"),
    ("odp", "application/vnd.oasis.opendocument.presentation"),
];

/// The media type of an extension (`png`, `PDF`), without ASCII case;
/// anything not in the table is `application/octet-stream`.
pub fn media_type_of(ext: &str) -> &'static str {
    let found = MEDIA_TYPES
        .iter()
        .find(|(e, _)| e.eq_ignore_ascii_case(ext));
    found.map_or("application/octet-stream", |(_, t)| t)
}

/// The extension of a name's last segment, lower case, without the dot.
pub fn extension(name: &str) -> Option<String> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let (stem, ext) = base.rsplit_once('.')?;
    (!stem.is_empty() && !ext.is_empty()).then(|| ext.to_ascii_lowercase())
}

/// The kind by the name's extension, without ASCII case.
pub fn kind_of(name: &str) -> Kind {
    let Some(ext) = extension(name) else {
        return Kind::Text;
    };
    let ext = ext.as_str();
    if IMAGES.contains(&ext) {
        return Kind::Image("an image");
    }
    if let Some((word, _)) = BINARIES.iter().find(|(_, list)| list.contains(&ext)) {
        return Kind::Binary(word);
    }
    if let Some((word, _)) = DOCUMENTS.iter().find(|(_, list)| list.contains(&ext)) {
        return Kind::Document(word);
    }
    match ext {
        "ipynb" => Kind::Notebook,
        "json" => Kind::Json,
        _ => Kind::Text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_by_extension() {
        assert_eq!(kind_of("Design/logo.PNG"), Kind::Image("an image"));
        assert_eq!(kind_of("a.tar"), Kind::Binary("an archive"));
        assert_eq!(kind_of("r.pdf"), Kind::Document("PDF"));
        assert_eq!(kind_of("s.Pptx"), Kind::Document("slides"));
        assert_eq!(kind_of("n.ipynb"), Kind::Notebook);
        assert_eq!(kind_of("c.json"), Kind::Json);
        assert_eq!(kind_of("icon.svg"), Kind::Text);
        assert_eq!(kind_of("Makefile"), Kind::Text);
        assert_eq!(kind_of(".env"), Kind::Text);
    }

    #[test]
    fn media_types_by_extension() {
        assert_eq!(media_type_of("JPG"), "image/jpeg");
        assert_eq!(media_type_of("tif"), "image/tiff");
        assert_eq!(media_type_of("pdf"), "application/pdf");
        assert_eq!(media_type_of(""), "application/octet-stream");
    }
}

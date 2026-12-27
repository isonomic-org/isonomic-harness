// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The files kit's error codes (`docs/kits-files.md`).

/// The path does not start with a linked folder's name.
pub const NOT_LINKED: &str = "files.not_linked";
/// The folder is linked for reading only.
pub const READ_ONLY: &str = "files.read_only";
/// The path, or a link on it, leads out of the linked folder.
pub const OUTSIDE_FOLDER: &str = "files.outside_folder";
/// Version-control metadata or the project instruction file.
pub const PROTECTED: &str = "files.protected";
/// Nothing is there.
pub const NOT_FOUND: &str = "files.not_found";
/// Something is already there.
pub const EXISTS: &str = "files.exists";
/// The file is not text.
pub const NOT_TEXT: &str = "files.not_text";
/// The file is over the size limit.
pub const TOO_LARGE: &str = "files.too_large";
/// `find` matched nowhere.
pub const NO_MATCH: &str = "files.no_match";
/// `find` matched more than one place.
pub const MANY_MATCHES: &str = "files.many_matches";
/// A move between two linked folders.
pub const CROSS_FOLDER: &str = "files.cross_folder";
/// An undo of a change whose places a later change touched, which is
/// to be undone first.
pub const CHANGED_SINCE: &str = "files.changed_since";
/// An undo of a change whose places no longer hold what it left: they
/// were changed some other way since, and the undo would replace that.
pub const UNDO_CONFLICT: &str = "files.undo_conflict";
/// `undo_change` found no change of this chat to undo there.
pub const NOTHING_TO_UNDO: &str = "files.nothing_to_undo";
/// The change was made with nothing kept for its undo.
pub const NOT_UNDOABLE: &str = "files.not_undoable";
/// The file no longer holds what the caller read.
pub const CHANGED: &str = "files.changed";
/// The file changed since this session read it, or under a change.
pub const STALE: &str = "files.stale";
/// A replace of a file this session has not read in full.
pub const NOT_READ: &str = "files.not_read";
/// A wildcard or a pattern that does not compile.
pub const BAD_PATTERN: &str = "files.bad_pattern";
/// The text holds a line that stands for content left out.
pub const PLACEHOLDER: &str = "files.placeholder";
/// The path is a folder where a file is needed.
pub const IS_FOLDER: &str = "files.is_folder";
/// No reader on this device for this kind of document.
pub const NO_READER: &str = "files.no_reader";
/// The document needs a password.
pub const ENCRYPTED: &str = "files.encrypted";
/// The file's kind cannot be changed by these tools yet.
pub const UNSUPPORTED: &str = "files.unsupported";
/// An undo of a change for which nothing was kept.
pub const NOT_KEPT: &str = "files.not_kept";
/// Every code of this module.
pub const ALL: &[&str] = &[
    NOT_LINKED,
    READ_ONLY,
    OUTSIDE_FOLDER,
    PROTECTED,
    NOT_FOUND,
    EXISTS,
    NOT_TEXT,
    TOO_LARGE,
    NO_MATCH,
    MANY_MATCHES,
    CROSS_FOLDER,
    CHANGED_SINCE,
    UNDO_CONFLICT,
    NOTHING_TO_UNDO,
    NOT_UNDOABLE,
    CHANGED,
    STALE,
    NOT_READ,
    BAD_PATTERN,
    PLACEHOLDER,
    IS_FOLDER,
    NO_READER,
    ENCRYPTED,
    UNSUPPORTED,
    NOT_KEPT,
];

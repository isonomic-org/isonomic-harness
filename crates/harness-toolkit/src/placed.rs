// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the kit tools that act on a path in a linked folder share, beside
//! the files kit: a string field, the path resolved, the folder access the
//! policy judges, and a service error as a result.

use crate::files::{resolve, FileSystem, FsError, Place};
use harness_core::access::{Access, PreviewItem};
use harness_core::kits::files_errors;
use harness_core::*;
use harness_tools::{ToolCtx, ToolDone};

/// A string field of the input, trimmed, or "".
pub(crate) fn field<'a>(input: &'a Value, key: &str) -> &'a str {
    input.get(key).and_then(Value::as_str).unwrap_or("").trim()
}

/// `path` resolved against the folders linked for the call's app.
pub(crate) fn resolve_in(fs: &dyn FileSystem, cx: &ToolCtx, path: &str) -> Result<Place, FsError> {
    resolve(&cx.app, &fs.linked(&cx.app), path)
}

/// `Err` when no tool writes at `at`: its folder is linked for reading
/// only, or it is a protected place. Checked before any approval.
pub(crate) fn writable(at: &Place) -> Result<(), FsError> {
    if at.read_only {
        let m = format!("{} is linked for reading only.", at.label);
        return Err(FsError::new(files_errors::READ_ONLY, m));
    }
    if at.protected() {
        let m = format!("{} is not changed by these tools.", at.logical());
        return Err(FsError::new(files_errors::PROTECTED, m));
    }
    Ok(())
}

/// A service error as the call's result.
pub(crate) fn failed(e: FsError) -> ToolDone {
    ToolDone::error(e.code, &e.message)
}

/// The access of a call on `at`, with the approval's lines.
pub(crate) fn folder_access(at: &Place, preview: Vec<PreviewItem>, reversible: bool) -> Access {
    Access {
        sensitive: false,
        scope: at.scope(),
        preview,
        reversible,
        remember: Remember::Session,
        confined: false,
        effects: None,
        also: Vec::new(),
        adds: Vec::new(),
    }
}

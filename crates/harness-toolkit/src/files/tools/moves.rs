// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `move_path` and `trash_path`: the service moves, the session forgets
//! what it saw of the old place.

use super::super::text::clip;
use super::super::{ChangeId, FsError, Place};
use super::{FilesTool, Ran, SHOWN_PATH};
use harness_tools::ToolCtx;

impl FilesTool {
    pub(super) async fn move_to(
        &self,
        cx: &ToolCtx,
        at: &Place,
        to: &Place,
        by: &ChangeId,
        keep: bool,
    ) -> Result<Ran, FsError> {
        self.fs().rename_with(at, to, by, keep).await?;
        self.kit
            .seen(&cx.session, |s| s.drop_file(&at.folder, &at.path));
        Ok(format!("Moved to {}.", clip(&to.logical(), SHOWN_PATH)).into())
    }

    pub(super) async fn trash(
        &self,
        cx: &ToolCtx,
        at: &Place,
        by: &ChangeId,
        keep: bool,
    ) -> Result<Ran, FsError> {
        self.fs().trash_with(at, by, keep).await?;
        self.kit
            .seen(&cx.session, |s| s.drop_file(&at.folder, &at.path));
        Ok(format!("Moved {} to the Trash.", clip(&at.logical(), SHOWN_PATH)).into())
    }
}

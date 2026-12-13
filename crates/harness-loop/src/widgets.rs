// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tools a step offers.

use crate::machine::Session;
use crate::*;

impl Session {
    /// The tools the next step offers.
    pub(crate) fn offered_tools(&self) -> Vec<ToolSpec> {
        self.cfg.tools.clone()
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The person taking over a session's browser and handing it back
//! (revision 7). Never part of a model request.

use serde::{Deserialize, Serialize};

/// The person took over a session's browser, or handed it back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserControl {
    /// The page taken over.
    pub page: String,
    /// True when the person took over, false when they handed back.
    pub on: bool,
    /// On hand back: the site the page was on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    /// On hand back: whether the person signed in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed_in: Option<bool>,
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `media` kit: `image_read`, which reads a picture's size and the
//! text found in it (`docs/kits-documents.md`), and the codes of the
//! picture and notification tools.

use super::{field, KitSpec};
use crate::kinds::{Concurrency, Effect, ScopeKind};

/// The tools of the `media` kit.
pub const MEDIA_SPECS: &[KitSpec] = &[KitSpec {
    kit: "media",
    name: "image_read",
    description:
        "Read a picture: its size and the text found in it. A model that can see also gets the picture.",
    fields: &[
        field("path", "string", "A picture, like Design/a.png", true),
        field(
            "region",
            "string",
            "Crop: x1,y1,x2,y2 in picture pixels",
            false,
        ),
    ],
    effects: &[Effect::ReadsPrivateData, Effect::IngestsUntrustedContent],
    concurrency: Concurrency::Parallel,
    scope: ScopeKind::Folder,
    core: false,
    since_revision: 11,
}];

/// The codes of `image_read`.
pub mod media_errors {
    /// The file is not a picture this build reads.
    pub const NOT_IMAGE: &str = "media.not_image";
    /// The picture is over 20 MiB.
    pub const TOO_LARGE: &str = "media.too_large";
    /// The region is not four ordered numbers inside the picture.
    pub const BAD_REGION: &str = "media.bad_region";
    /// No text reader on this device and the model cannot see pictures.
    pub const NO_READER: &str = "media.no_reader";
    /// Every code above.
    pub const ALL: &[&str] = &[NOT_IMAGE, TOO_LARGE, BAD_REGION, NO_READER];
}

/// The codes of `notify`.
pub mod notify_errors {
    /// One notification a turn, six an hour.
    pub const TOO_OFTEN: &str = "notify.too_often";
    /// The text or the title is over its limit.
    pub const TOO_LONG: &str = "notify.too_long";
    /// The text is empty.
    pub const BLANK: &str = "notify.blank";
    /// Every code above.
    pub const ALL: &[&str] = &[TOO_OFTEN, TOO_LONG, BLANK];
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Still pictures of windows: what to take, and what was stored.

use super::AppRef;
use crate::watch::Overlay;
use harness_core::BlobId;

/// A region of a picture, in that picture's pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width.
    pub w: u32,
    /// Height.
    pub h: u32,
}

/// What to take a picture of.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PictureAsk {
    /// The app's identifier; `None` for the app in use; `"screen"` for
    /// the main display.
    pub app: Option<String>,
    /// A region of the window: the region and the size of the full
    /// picture it was given in.
    pub region: Option<(Region, (u32, u32))>,
    /// The longest edge of the stored picture, in pixels.
    pub long_edge: u32,
}

impl PictureAsk {
    /// A picture of a whole window.
    pub fn window(app: Option<String>, long_edge: u32) -> Self {
        Self {
            app,
            region: None,
            long_edge,
        }
    }

    /// A picture of `region` of a window whose full picture is `of`.
    pub fn region(app: String, region: Region, of: (u32, u32), long_edge: u32) -> Self {
        Self {
            app: Some(app),
            region: Some((region, of)),
            long_edge,
        }
    }
}

/// One recognised text box, in the stored picture's pixels (its centre).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recognised {
    /// What was read.
    pub text: String,
    /// Across.
    pub x: u32,
    /// Down.
    pub y: u32,
}

/// A stored picture. The harness never holds its bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    /// The stored JPEG.
    pub blob: BlobId,
    /// Its size in bytes.
    pub bytes: u64,
    /// A hash of the stored bytes, for "same as before".
    pub hash: u64,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Stored pixels per native pixel, at most 1 for a whole window.
    pub scale: f64,
    /// The app.
    pub app: AppRef,
    /// The window's title.
    pub window: String,
    /// The window's size in points when the picture was taken.
    pub window_size: (u32, u32),
    /// Recognised text in reading order; `None` when recognition failed.
    pub lines: Option<Vec<Recognised>>,
    /// Windows left out of a display picture: "Keys (excluded)".
    pub left_out: Vec<String>,
    /// Whether the product's own overlays were left out (rule LIV-17.4).
    pub overlay: Overlay,
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `media` kit (`docs/kits-documents.md`): `image_read` reads a
//! picture's size and the text found in it, through an [`ImageReader`]
//! the engine gives. [`FakeImages`] is the scripted reader and
//! [`contract`] the suite every reader passes.

pub mod contract;
mod fake;
mod tools;

pub use fake::FakeImages;

use crate::files::{FileSystem, Place};
use harness_core::future::BoxFuture;
use harness_core::kits::media_errors as code;
use harness_core::*;
use harness_tools::{Kit, Tool};
use std::any::Any;
use std::sync::Arc;

/// A picture's facts, from its header only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageFacts {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `png`, `jpeg`, `webp` or `gif`.
    pub kind: String,
    /// The file's size.
    pub bytes: u64,
}

/// What to read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageSource {
    /// The picture.
    pub place: Place,
    /// Only this part: x1, y1, x2, y2 in picture pixels.
    pub region: Option<(u32, u32, u32, u32)>,
    /// A page of a document; `None` in this build.
    pub page: Option<u32>,
}

/// What a read found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageRead {
    /// The picture's facts.
    pub facts: ImageFacts,
    /// Recognised lines, in reading order.
    pub lines: Vec<String>,
    /// A stored normalised copy (longest side at most 2,048 pixels), when
    /// one was made.
    pub blob: Option<BlobId>,
    /// A description of the picture; `None` in this build.
    pub description: Option<String>,
}

/// A reader's failure, with one of `harness_core::kits::media_errors` or a
/// `files.*` code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaError {
    /// The code.
    pub code: &'static str,
    /// What the model reads.
    pub message: String,
}

impl MediaError {
    /// An error with a code and a message.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// Reads pictures on the device. The engine implements it with its helper.
pub trait ImageReader: Send + Sync {
    /// Whether text recognition can run on this device.
    fn available(&self) -> bool;
    /// Size and type, from the file's header only.
    fn facts<'a>(&'a self, at: &'a Place) -> BoxFuture<'a, Result<ImageFacts, MediaError>>;
    /// Recognised lines in reading order, and a stored normalised copy
    /// when one was made. An animated picture gives its first frame.
    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        src: &'a ImageSource,
    ) -> BoxFuture<'a, Result<ImageRead, MediaError>>;
}

/// `x1,y1,x2,y2`: exactly four whole numbers, spaces allowed around them,
/// with `x1 < x2` and `y1 < y2`. The bounds of the picture are the tool's
/// to check.
pub fn parse_region(text: &str) -> Result<(u32, u32, u32, u32), MediaError> {
    let bad = || {
        MediaError::new(
            code::BAD_REGION,
            "region must be x1,y1,x2,y2 with x1<x2 and y1<y2",
        )
    };
    let parts: Vec<u32> = text
        .split(',')
        .map(|p| p.trim().parse::<u32>())
        .collect::<Result<_, _>>()
        .map_err(|_| bad())?;
    match parts[..] {
        [x1, y1, x2, y2] if x1 < x2 && y1 < y2 => Ok((x1, y1, x2, y2)),
        _ => Err(bad()),
    }
}

/// The media kit: `image_read`.
pub struct MediaKit {
    fs: Arc<dyn FileSystem>,
    reader: Option<Arc<dyn ImageReader>>,
}

impl MediaKit {
    /// The kit over the linked folders and the device's reader, if any.
    pub fn new(fs: Arc<dyn FileSystem>, reader: Option<Arc<dyn ImageReader>>) -> Arc<Self> {
        Arc::new(Self { fs, reader })
    }

    /// Its one tool.
    pub fn tools(self: &Arc<Self>) -> Vec<Arc<dyn Tool>> {
        self.made()
    }

    fn made(&self) -> Vec<Arc<dyn Tool>> {
        let tool = tools::ImageReadTool::new(self.fs.clone(), self.reader.clone());
        vec![Arc::new(tool)]
    }
}

impl Kit for MediaKit {
    fn name(&self) -> &'static str {
        "media"
    }

    fn tools(&self, _: &AppId, _: &SessionId, _: &SessionClass) -> Vec<Arc<dyn Tool>> {
        self.made()
    }

    /// Nothing is kept.
    fn forget<'a>(&'a self, _: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>> {
        harness_core::future::ready(Ok(()))
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }
}

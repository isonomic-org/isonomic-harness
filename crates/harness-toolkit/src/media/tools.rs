// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `image_read`: the checks in order, then the reader, then the result's
//! header and lines.

use super::{parse_region, ImageFacts, ImageReader, ImageSource, MediaError};
use crate::files::kinds::{kind_of, Kind};
use crate::files::{FileSystem, Place};
use crate::placed::{failed, field, folder_access, resolve_in};
use harness_core::access::{Access, PreviewItem, Subjects};
use harness_core::attach::size_text;
use harness_core::future::BoxFuture;
use harness_core::kits::{media_errors as code, MEDIA_SPECS};
use harness_core::offer::KitMember;
use harness_core::*;
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

/// The largest picture read, in bytes.
const READ_MAX: u64 = 20 << 20;

/// `image_read`.
pub(super) struct ImageReadTool {
    fs: Arc<dyn FileSystem>,
    reader: Option<Arc<dyn ImageReader>>,
}

/// A call refused before or by the reader.
type Refused = Box<ToolDone>;

fn refused(e: MediaError) -> Refused {
    Box::new(ToolDone::error(e.code, &e.message))
}

/// The media type of a picture kind.
fn media_type(kind: &str) -> String {
    match kind {
        "jpg" => "image/jpeg".into(),
        k => format!("image/{k}"),
    }
}

/// The result's text: the header, then the lines or why there are none.
fn result_text(
    name: &str,
    f: &ImageFacts,
    region: Option<&str>,
    lines: Option<&[String]>,
) -> String {
    let mut head = format!(
        "image {name} {}x{} {} {} bytes",
        f.width, f.height, f.kind, f.bytes
    );
    if let Some(r) = region {
        head.push_str(&format!(" region {r}"));
    }
    match lines {
        Some([]) => format!("{head}\ntext: none"),
        Some(lines) => format!("{head}\ntext:\n{}", lines.join("\n")),
        None => format!("{head}\ntext: not read (no text reader on this device)"),
    }
}

impl ImageReadTool {
    pub(super) fn new(fs: Arc<dyn FileSystem>, reader: Option<Arc<dyn ImageReader>>) -> Self {
        Self { fs, reader }
    }

    /// The reader, when one can run on this device.
    fn reader(&self) -> Option<&Arc<dyn ImageReader>> {
        self.reader.as_ref().filter(|r| r.available())
    }

    async fn run(&self, input: &Value, cx: &ToolCtx) -> Result<ToolDone, Refused> {
        let at =
            resolve_in(&*self.fs, cx, field(input, "path")).map_err(|e| Box::new(failed(e)))?;
        let path = at.logical();
        let not_image = || {
            MediaError::new(
                code::NOT_IMAGE,
                format!("{path} is not a picture (png, jpeg, webp, gif)"),
            )
        };
        if !matches!(kind_of(at.name()), Kind::Image(_)) {
            return Err(refused(not_image()));
        }
        if let Ok(Some(entry)) = self.fs.stat(&at).await {
            too_large(&path, entry.size).map_err(refused)?;
        }
        let Some(reader) = self.reader.as_ref() else {
            return Err(refused(no_reader()));
        };
        let facts = reader.facts(&at).await.map_err(|_| refused(not_image()))?;
        too_large(&path, facts.bytes).map_err(refused)?;
        let written = field(input, "region");
        let region = match written {
            "" => None,
            r => Some(Self::region(r, &facts).map_err(refused)?),
        };
        let Some(reader) = self.reader() else {
            return Err(refused(no_reader()));
        };
        let src = ImageSource {
            place: at.clone(),
            region,
            page: None,
        };
        let read = reader.read(&cx.session, &src).await.map_err(refused)?;
        let lines: Vec<String> = (read.lines.iter())
            .map(|l| l.trim().to_owned())
            .filter(|l| !l.is_empty())
            .collect();
        let shown = region.map(|(a, b, c, d)| format!("{a},{b},{c},{d}"));
        let text = result_text(at.name(), &facts, shown.as_deref(), Some(&lines));
        let mut done = ToolDone::ok(text);
        done.meta = read.blob.map(|blob| {
            let image = Value::object([
                ("blob", Value::from(blob.as_str())),
                ("media_type", Value::from(media_type(&facts.kind).as_str())),
                ("width", Value::from(u64::from(facts.width))),
                ("height", Value::from(u64::from(facts.height))),
            ]);
            Value::object([("image", image)])
        });
        Ok(done)
    }

    /// The region, inside the picture.
    fn region(text: &str, f: &ImageFacts) -> Result<(u32, u32, u32, u32), MediaError> {
        let inside = |(_, _, x2, y2): (u32, u32, u32, u32)| x2 <= f.width && y2 <= f.height;
        match parse_region(text) {
            Ok(r) if inside(r) => Ok(r),
            _ => Err(MediaError::new(
                code::BAD_REGION,
                format!(
                    "region must be x1,y1,x2,y2 with x1<x2 and y1<y2 inside {}x{}",
                    f.width, f.height
                ),
            )),
        }
    }
}

/// Refuse a picture over the read limit, from its size alone.
fn too_large(path: &str, bytes: u64) -> Result<(), MediaError> {
    if bytes <= READ_MAX {
        return Ok(());
    }
    let m = format!(
        "{path} is {}; the limit is {}",
        size_text(bytes),
        size_text(READ_MAX)
    );
    Err(MediaError::new(code::TOO_LARGE, m))
}

fn no_reader() -> MediaError {
    MediaError::new(
        code::NO_READER,
        "no text reader on this device and the model cannot see pictures",
    )
}

/// The place a call names, for its access and deny rules.
fn place_of(fs: &dyn FileSystem, input: &Value, cx: &ToolCtx) -> Option<Place> {
    resolve_in(fs, cx, field(input, "path")).ok()
}

impl Tool for ImageReadTool {
    fn spec(&self) -> ToolSpec {
        MEDIA_SPECS[0].tool_spec()
    }

    fn kit(&self) -> Option<KitMember> {
        Some(MEDIA_SPECS[0].member())
    }

    fn subjects(&self, input: &Value, cx: &ToolCtx) -> Subjects {
        let at = place_of(&*self.fs, input, cx);
        Subjects::Listed(at.iter().map(Place::logical).collect())
    }

    fn access<'a>(
        &'a self,
        input: &'a Value,
        cx: &'a ToolCtx,
    ) -> Option<BoxFuture<'a, Result<Access, ToolDone>>> {
        Some(Box::pin(async move {
            let at = resolve_in(&*self.fs, cx, field(input, "path")).map_err(failed)?;
            let mut preview = vec![PreviewItem::new("File", &at.logical())];
            if let Ok(Some(entry)) = self.fs.stat(&at).await {
                preview.push(PreviewItem::new("Size", &size_text(entry.size)));
            }
            Ok(folder_access(&at, preview, true))
        }))
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let done = self.run(input, cx).await.unwrap_or_else(|e| *e);
            ToolOutput::Done(done)
        })
    }
}

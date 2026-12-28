// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Checks 11, 12 and 14: pictures, their coordinates, and the clipboard.

use super::{ask, failed, notes, refused, Bench, Ran, NOTES};
use crate::screen::geometry::scaled;
use crate::screen::{PictureAsk, Region, ScreenAction, Spot};
use harness_core::future::BoxFuture;
use harness_core::kits::computer_errors::{OUT_OF_BOUNDS, SECRET_CLIP};
use harness_core::SessionId;

/// 11: a picture's size is `scaled` of the native size, never over the edge.
pub(super) fn scale(b: &dyn Bench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let d = b.desktop();
        let full = PictureAsk::window(Some(NOTES.into()), u32::MAX);
        let native = failed(d.picture(&s, &full).await, "picture")?;
        for edge in [768, 1280] {
            let p = failed(
                d.picture(&s, &PictureAsk::window(Some(NOTES.into()), edge))
                    .await,
                "picture",
            )?;
            let (w, h, _) = scaled((native.width, native.height), edge);
            if p.width.abs_diff(w) > 1 || p.height.abs_diff(h) > 1 {
                return Err(format!("{}x{} is not {w}x{h}", p.width, p.height));
            }
            if p.width.max(p.height) > edge {
                return Err(format!("a picture is over {edge} pixels"));
            }
        }
        Ok(None)
    })
}

/// 12: a region past the picture's edge and a point outside the window are refused.
pub(super) fn outside(b: &dyn Bench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let d = b.desktop();
        let p = failed(
            d.picture(&s, &PictureAsk::window(Some(NOTES.into()), 1280))
                .await,
            "picture",
        )?;
        let size = (p.width, p.height);
        let past = Region {
            x: p.width.saturating_sub(8),
            y: 0,
            w: 16,
            h: 16,
        };
        let region = PictureAsk::region(NOTES.into(), past, size, 1280);
        refused(d.picture(&s, &region).await, OUT_OF_BOUNDS, "region")?;
        let view = notes(b, &s).await?;
        let point = Spot::Point {
            x: f64::from(view.size.0) + 5.0,
            y: 5.0,
        };
        let click = ask(&s, view.state, ScreenAction::Click, Some(point), "");
        refused(d.target(&click).await, OUT_OF_BOUNDS, "point")?;
        Ok(None)
    })
}

/// 14: a concealed entry is refused, and the refusal holds neither its
/// text nor its length.
pub(super) fn concealed(b: &dyn Bench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let secret = "s3cret-token";
        b.conceal_clipboard(secret);
        match b.desktop().clip_read(&s).await {
            Err(e) if e.code == SECRET_CLIP => {
                let len = secret.chars().count().to_string();
                match e.message.contains(secret) || e.message.contains(&len) {
                    true => Err("the refusal tells the entry".into()),
                    false => Ok(None),
                }
            }
            other => refused(other, SECRET_CLIP, "clip_read").map(|_| None),
        }
    })
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`FakeImages`]: a scripted picture reader. Pictures are keyed by their
//! logical path (`Design/shot.png`).

use super::{ImageFacts, ImageRead, ImageReader, ImageSource, MediaError};
use crate::files::Place;
use harness_core::future::{ready, BoxFuture};
use harness_core::kits::media_errors as code;
use harness_core::*;
use std::collections::BTreeMap;
use std::sync::Mutex;

/// A line's box: x1, y1, x2, y2.
type Area = (u32, u32, u32, u32);

/// A picture's facts and its lines, each with its box when it has one.
type Picture = (ImageFacts, Vec<(String, Option<Area>)>);

#[derive(Default)]
struct State {
    pictures: BTreeMap<String, Picture>,
    unavailable: bool,
    copies: bool,
    panics: bool,
    reads: Vec<ImageSource>,
}

/// The scripted reader.
#[derive(Default)]
pub struct FakeImages {
    state: Mutex<State>,
}

impl FakeImages {
    /// A reader with no pictures.
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A picture at `path` with these facts and lines.
    pub fn picture(&self, path: &str, facts: ImageFacts, lines: &[&str]) {
        let lines = lines.iter().map(|l| ((*l).to_owned(), None)).collect();
        self.state().pictures.insert(path.into(), (facts, lines));
    }

    /// A picture whose lines each lie in a box, for region reads.
    pub fn picture_at(&self, path: &str, facts: ImageFacts, lines: &[(&str, Area)]) {
        let lines = lines
            .iter()
            .map(|(l, b)| ((*l).to_owned(), Some(*b)))
            .collect();
        self.state().pictures.insert(path.into(), (facts, lines));
    }

    /// Text recognition cannot run on this device.
    pub fn unavailable(&self) {
        self.state().unavailable = true;
    }

    /// Whether a read stores a normalised copy.
    pub fn stores_copy(&self, on: bool) {
        self.state().copies = on;
    }

    /// `read` panics if called.
    pub fn panics_on_read(&self) {
        self.state().panics = true;
    }

    /// The sources read, in order.
    pub fn reads(&self) -> Vec<ImageSource> {
        self.state().reads.clone()
    }
}

/// Whether `inner` lies inside `outer`.
fn inside(inner: Area, outer: Area) -> bool {
    inner.0 >= outer.0 && inner.1 >= outer.1 && inner.2 <= outer.2 && inner.3 <= outer.3
}

fn not_image(at: &Place) -> MediaError {
    let m = format!("{} is not a picture (png, jpeg, webp, gif)", at.logical());
    MediaError::new(code::NOT_IMAGE, m)
}

impl ImageReader for FakeImages {
    fn available(&self) -> bool {
        !self.state().unavailable
    }

    fn facts<'a>(&'a self, at: &'a Place) -> BoxFuture<'a, Result<ImageFacts, MediaError>> {
        let found = self
            .state()
            .pictures
            .get(&at.logical())
            .map(|p| p.0.clone());
        ready(found.ok_or_else(|| not_image(at)))
    }

    fn read<'a>(
        &'a self,
        _session: &'a SessionId,
        src: &'a ImageSource,
    ) -> BoxFuture<'a, Result<ImageRead, MediaError>> {
        let mut st = self.state();
        assert!(!st.panics, "the reader was asked to read");
        st.reads.push(src.clone());
        let Some((facts, lines)) = st.pictures.get(&src.place.logical()).cloned() else {
            return ready(Err(not_image(&src.place)));
        };
        let keeps = |area: &Option<Area>| match (src.region, area) {
            (Some(r), Some(a)) => inside(*a, r),
            _ => true,
        };
        let lines = lines.into_iter().filter(|(_, a)| keeps(a)).map(|(l, _)| l);
        let blob = st
            .copies
            .then(|| BlobId::new(format!("blb_copy_{}", st.reads.len())));
        ready(Ok(ImageRead {
            facts,
            lines: lines.collect(),
            blob,
            description: None,
        }))
    }
}

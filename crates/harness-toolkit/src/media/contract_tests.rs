// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The suite on the fake, and its two canaries.

use super::*;
use crate::media::{FakeImages, ImageFacts, ImageRead, MediaError};
use harness_core::future::BoxFuture;

fn facts(width: u32, height: u32, kind: &str) -> ImageFacts {
    ImageFacts {
        width,
        height,
        kind: kind.into(),
        bytes: 12_345,
    }
}

fn place(name: &str) -> Place {
    Place {
        app: AppId::from("chat"),
        folder: "f1".into(),
        label: "Design".into(),
        read_only: false,
        path: name.into(),
    }
}

const NAMES: [(Sample, &str); 6] = [
    (Sample::TwoLines, "two.png"),
    (Sample::Columns, "columns.png"),
    (Sample::Animated, "anim.gif"),
    (Sample::Large, "large.png"),
    (Sample::NotAPicture, "notes.png"),
    (Sample::NoText, "blank.png"),
];

/// The fake with the samples, or a broken reader over it.
struct FakeBench(Arc<dyn ImageReader>);

fn fake() -> Arc<FakeImages> {
    let f = FakeImages::new();
    let two = [
        ("Invoice 7", (10, 10, 300, 60)),
        ("Total 42.10", (10, 400, 300, 450)),
    ];
    f.picture_at("Design/two.png", facts(800, 600, "png"), &two);
    f.picture("Design/anim.gif", facts(100, 100, "gif"), &["Frame 1"]);
    f.picture("Design/large.png", facts(4000, 3000, "png"), &[]);
    f.picture("Design/blank.png", facts(10, 10, "png"), &[]);
    Arc::new(f)
}

impl ImageBench for FakeBench {
    fn reader(&self) -> Arc<dyn ImageReader> {
        self.0.clone()
    }
    fn place(&self, sample: Sample) -> Place {
        let (_, name) = NAMES.iter().find(|(s, _)| *s == sample).unwrap();
        place(name)
    }
    fn copy_side(&self, _: &BlobId) -> u32 {
        2048
    }
    fn can(&self, case: &str) -> bool {
        !REAL_ONLY.contains(&case)
    }
}

#[test]
fn the_fake_passes_all_but_the_real_cases() {
    let report = run(&FakeBench(fake()));
    assert_eq!(report.ran.len(), CASES.len() - REAL_ONLY.len());
    let skipped: Vec<&str> = report.skipped.iter().map(|(c, _)| *c).collect();
    assert_eq!(skipped, REAL_ONLY);
}

/// Gives lines bottom up.
struct ReversedLines(Arc<FakeImages>);
/// Reads the whole picture whatever the region.
struct IgnoresRegion(Arc<FakeImages>);

impl ImageReader for ReversedLines {
    fn available(&self) -> bool {
        true
    }
    fn facts<'a>(&'a self, at: &'a Place) -> BoxFuture<'a, Result<ImageFacts, MediaError>> {
        self.0.facts(at)
    }
    fn read<'a>(
        &'a self,
        s: &'a SessionId,
        src: &'a ImageSource,
    ) -> BoxFuture<'a, Result<ImageRead, MediaError>> {
        Box::pin(async move {
            let mut read = self.0.read(s, src).await?;
            read.lines.reverse();
            Ok(read)
        })
    }
}

impl ImageReader for IgnoresRegion {
    fn available(&self) -> bool {
        true
    }
    fn facts<'a>(&'a self, at: &'a Place) -> BoxFuture<'a, Result<ImageFacts, MediaError>> {
        self.0.facts(at)
    }
    fn read<'a>(
        &'a self,
        s: &'a SessionId,
        src: &'a ImageSource,
    ) -> BoxFuture<'a, Result<ImageRead, MediaError>> {
        Box::pin(async move {
            let whole = ImageSource {
                region: None,
                ..src.clone()
            };
            self.0.read(s, &whole).await
        })
    }
}

#[test]
#[should_panic(expected = "lines_come_in_reading_order")]
fn reversed_lines_fail() {
    run(&FakeBench(Arc::new(ReversedLines(fake()))));
}

#[test]
#[should_panic(expected = "a_region_reads_only_that_part")]
fn ignoring_the_region_fails() {
    run(&FakeBench(Arc::new(IgnoresRegion(fake()))));
}

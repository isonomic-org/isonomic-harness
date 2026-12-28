// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The contract suite every [`ImageReader`] passes. A bench gives the
//! reader and six sample pictures; a bench may decline a case only by
//! saying so in [`ImageBench::can`], and the fake declines exactly the
//! cases marked real only.

use super::{ImageReader, ImageSource};
use crate::files::Place;
use crate::suite::run_cases;
pub use crate::suite::Report;
use harness_core::contract::wait;
use harness_core::kits::media_errors as code;
use harness_core::*;
use std::sync::Arc;

/// The sample pictures a bench provides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sample {
    /// An 800 by 600 png: `Invoice 7` in its top half, `Total 42.10` in
    /// its bottom half.
    TwoLines,
    /// Two columns: `Left one`, `Left two` beside `Right one`,
    /// `Right two`.
    Columns,
    /// An animated gif whose first frame says `Frame 1`, its second
    /// `Frame 2`.
    Animated,
    /// A picture over 2,048 pixels a side.
    Large,
    /// A text file named like a picture.
    NotAPicture,
    /// A picture with no text.
    NoText,
}

/// What the suite needs from a backend.
pub trait ImageBench {
    /// The reader to test.
    fn reader(&self) -> Arc<dyn ImageReader>;
    /// Where a sample is.
    fn place(&self, sample: Sample) -> Place;
    /// The longest side, in pixels, of a stored copy.
    fn copy_side(&self, blob: &BlobId) -> u32;
    /// Whether the bench runs `case`. Yes by default.
    fn can(&self, _case: &str) -> bool {
        true
    }
}

/// The cases, in the order they run. The last two are real only.
pub const CASES: &[&str] = &[
    "facts_come_from_the_header",
    "lines_come_in_reading_order",
    "a_region_reads_only_that_part",
    "a_file_that_is_not_a_picture_is_refused",
    "an_animated_picture_gives_its_first_frame",
    "a_picture_without_text_gives_no_lines",
    "a_stored_copy_is_at_most_2048_a_side",
    "columns_are_read_one_after_the_other",
];

/// The cases a fake declines: they need a real reader.
pub const REAL_ONLY: &[&str] = &[
    "a_stored_copy_is_at_most_2048_a_side",
    "columns_are_read_one_after_the_other",
];

fn lines<B: ImageBench>(
    b: &B,
    sample: Sample,
    region: Option<(u32, u32, u32, u32)>,
) -> Vec<String> {
    let src = ImageSource {
        place: b.place(sample),
        region,
        page: None,
    };
    let read = wait(b.reader().read(&SessionId::from("s1"), &src));
    read.expect("the picture reads").lines
}

fn case<B: ImageBench>(b: &B, name: &str) {
    let reader = b.reader();
    match name {
        "facts_come_from_the_header" => {
            let f = wait(reader.facts(&b.place(Sample::TwoLines))).expect("facts");
            assert_eq!((f.width, f.height, f.kind.as_str()), (800, 600, "png"));
            assert!(f.bytes > 0);
        }
        "lines_come_in_reading_order" => {
            assert_eq!(
                lines(b, Sample::TwoLines, None),
                ["Invoice 7", "Total 42.10"]
            );
        }
        "a_region_reads_only_that_part" => {
            assert_eq!(
                lines(b, Sample::TwoLines, Some((0, 0, 800, 300))),
                ["Invoice 7"]
            );
        }
        "a_file_that_is_not_a_picture_is_refused" => {
            let e = wait(reader.facts(&b.place(Sample::NotAPicture))).unwrap_err();
            assert_eq!(e.code, code::NOT_IMAGE);
        }
        "an_animated_picture_gives_its_first_frame" => {
            assert_eq!(lines(b, Sample::Animated, None), ["Frame 1"]);
        }
        "a_picture_without_text_gives_no_lines" => {
            assert!(lines(b, Sample::NoText, None).is_empty());
        }
        "a_stored_copy_is_at_most_2048_a_side" => {
            let src = ImageSource {
                place: b.place(Sample::Large),
                region: None,
                page: None,
            };
            let read = wait(reader.read(&SessionId::from("s1"), &src)).expect("reads");
            let blob = read.blob.expect("a copy was stored");
            assert!(b.copy_side(&blob) <= 2048);
        }
        "columns_are_read_one_after_the_other" => {
            let want = ["Left one", "Left two", "Right one", "Right two"];
            assert_eq!(lines(b, Sample::Columns, None), want);
        }
        other => panic!("no case {other}"),
    }
}

/// Run every case the bench can run; a failed case panics with its name.
pub fn run<B: ImageBench>(bench: &B) -> Report {
    run_cases(CASES, |c| bench.can(c), |c| case(bench, c))
}

#[cfg(test)]
#[path = "contract_tests.rs"]
mod tests;

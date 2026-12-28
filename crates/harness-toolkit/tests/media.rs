// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `image_read`: regions, the result's header and lines, and the size
//! refusal that comes before any reading.

mod files_common;

use files_common::*;
use harness_core::kits::media_errors;
use harness_toolkit::media::{parse_region, FakeImages, ImageFacts, MediaKit};
use std::sync::Arc;

fn facts(width: u32, height: u32, bytes: u64) -> ImageFacts {
    ImageFacts {
        width,
        height,
        kind: "png".into(),
        bytes,
    }
}

/// The files bench with the media kit's tools over a fake reader.
fn media(reader: &Arc<FakeImages>) -> Bench {
    let mut b = bench();
    let kit = MediaKit::new(b.fs.clone(), Some(reader.clone()));
    b.tools = kit.tools();
    b
}

// T-KIT-03-1
#[test]
fn region_must_be_four_ordered_numbers() {
    assert_eq!(parse_region("0,0,100,50").unwrap(), (0, 0, 100, 50));
    for bad in ["10,10,5,50", "1,2,3"] {
        let e = parse_region(bad).unwrap_err();
        assert_eq!(e.code, media_errors::BAD_REGION, "{bad}");
    }
}

// T-KIT-03-2
#[test]
fn image_read_returns_header_text_and_no_description() {
    let reader = Arc::new(FakeImages::new());
    reader.picture(
        "Design/shot.png",
        facts(800, 600, 12_345),
        &["Invoice 7", "Total 42.10"],
    );
    let b = media(&reader);
    b.fs.put_hollow("f1", "shot.png", 12_345);
    let done = b.run("image_read", r#"{"path":"Design/shot.png"}"#);
    let want = "image shot.png 800x600 png 12345 bytes\ntext:\nInvoice 7\nTotal 42.10";
    assert_eq!(done.ok(), want);
    assert!(done.meta.is_none(), "no copy, no description");
}

// T-KIT-03-4
#[test]
fn oversize_image_is_refused_from_metadata() {
    let reader = Arc::new(FakeImages::new());
    reader.panics_on_read();
    let b = media(&reader);
    b.fs.put_hollow("f1", "big.png", 26_214_400);
    let done = b.run("image_read", r#"{"path":"Design/big.png"}"#);
    assert_eq!(done.code(), media_errors::TOO_LARGE);
    assert!(reader.reads().is_empty());
}

#[test]
fn a_region_outside_the_picture_is_refused() {
    let reader = Arc::new(FakeImages::new());
    reader.picture("Design/shot.png", facts(800, 600, 10), &["x"]);
    let b = media(&reader);
    b.fs.put_hollow("f1", "shot.png", 10);
    let done = b.run(
        "image_read",
        r#"{"path":"Design/shot.png","region":"0,0,900,50"}"#,
    );
    assert_eq!(done.code(), media_errors::BAD_REGION);
    assert!(done.text.ends_with("inside 800x600"), "{}", done.text);
}

#[test]
fn a_text_file_is_not_a_picture() {
    let reader = Arc::new(FakeImages::new());
    let b = media(&reader);
    b.fs.put("f1", "notes.txt", "hi");
    let done = b.run("image_read", r#"{"path":"Design/notes.txt"}"#);
    assert_eq!(done.code(), media_errors::NOT_IMAGE);
}

#[test]
fn no_reader_on_the_device_says_so() {
    let reader = Arc::new(FakeImages::new());
    reader.picture("Design/shot.png", facts(8, 6, 10), &["x"]);
    reader.unavailable();
    let b = media(&reader);
    b.fs.put_hollow("f1", "shot.png", 10);
    let done = b.run("image_read", r#"{"path":"Design/shot.png"}"#);
    assert_eq!(done.code(), media_errors::NO_READER);
}

#[test]
fn a_stored_copy_is_in_the_meta() {
    let reader = Arc::new(FakeImages::new());
    reader.picture("Design/shot.png", facts(8, 6, 10), &[]);
    reader.stores_copy(true);
    let b = media(&reader);
    b.fs.put_hollow("f1", "shot.png", 10);
    let done = b.run("image_read", r#"{"path":"Design/shot.png"}"#);
    assert!(done.ok().ends_with("\ntext: none"));
    let image = done.meta("image").expect("image meta");
    assert_eq!(
        image.get("media_type").and_then(|v| v.as_str()),
        Some("image/png")
    );
}

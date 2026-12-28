// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pictures attached to a message (`docs/kits-documents.md`): the limits a
//! message's pictures keep, and the one line a request holds for each.

use crate::block::{attachment_names, ATTACH_INLINE};
use crate::Attachment;

/// Limits on the pictures of one message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageLimits {
    /// Pictures a message.
    pub count: usize,
    /// Bytes of one picture.
    pub bytes_each: u64,
    /// Bytes of all of them.
    pub bytes_all: u64,
    /// Pixels of one picture.
    pub pixels: u64,
    /// Pixels a side.
    pub side: u32,
}

impl ImageLimits {
    /// 20 pictures, 50 MiB each, 200 MiB together, 64,000,000 pixels,
    /// 65,535 a side.
    pub const DEFAULT: ImageLimits = ImageLimits {
        count: 20,
        bytes_each: 50 << 20,
        bytes_all: 200 << 20,
        pixels: 64_000_000,
        side: 65_535,
    };
}

/// Why a message's attachments were refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachError {
    /// One of [`attach_errors`].
    pub code: &'static str,
    /// What the person reads.
    pub message: String,
}

/// `attachment.too_many`, `attachment.too_large`, `attachment.invalid`.
pub mod attach_errors {
    /// Over 20 pictures in one message.
    pub const TOO_MANY: &str = "attachment.too_many";
    /// A picture, or all of them, over the byte limit.
    pub const TOO_LARGE: &str = "attachment.too_large";
    /// A picture's size in pixels is out of bounds.
    pub const INVALID: &str = "attachment.invalid";
    /// Every code above.
    pub const ALL: &[&str] = &[TOO_MANY, TOO_LARGE, INVALID];
}

/// Whether a media type is a picture this build takes: png, jpeg, webp,
/// gif.
pub fn is_image(media_type: &str) -> bool {
    matches!(
        media_type,
        "image/png" | "image/jpeg" | "image/webp" | "image/gif"
    )
}

/// A size for people: `812 bytes`, `47 KB`, `61 MB`: bytes under 1,024,
/// else whole units rounded down, in powers of 1,024.
pub fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} bytes");
    }
    let mut n = bytes / 1024;
    let mut unit = 0;
    while n >= 1024 && unit + 1 < UNITS.len() {
        n /= 1024;
        unit += 1;
    }
    format!("{n} {}", UNITS[unit])
}

fn refuse(code: &'static str, message: String) -> Result<(), AttachError> {
    Err(AttachError { code, message })
}

/// Check the pictures among `items`, in order: their count, each one's
/// bytes, all their bytes, each one's pixels. Other attachments pass, and
/// so does a picture whose size in pixels is not known.
pub fn check_attachments(items: &[Attachment], limits: &ImageLimits) -> Result<(), AttachError> {
    let pictures: Vec<&Attachment> = items.iter().filter(|a| is_image(&a.media_type)).collect();
    if pictures.len() > limits.count {
        let m = format!("at most {} images a message", limits.count);
        return refuse(attach_errors::TOO_MANY, m);
    }
    let limit = size_text(limits.bytes_each);
    if let Some(a) = pictures.iter().find(|a| a.bytes > limits.bytes_each) {
        let m = format!("{} is {}; the limit is {limit}", a.name, size_text(a.bytes));
        return refuse(attach_errors::TOO_LARGE, m);
    }
    let all: u64 = pictures.iter().map(|a| a.bytes).sum();
    if all > limits.bytes_all {
        let (all, limit) = (size_text(all), size_text(limits.bytes_all));
        let m = format!("images total {all}; the limit is {limit}");
        return refuse(attach_errors::TOO_LARGE, m);
    }
    for a in pictures {
        let (Some(w), Some(h)) = (a.width, a.height) else {
            continue;
        };
        let side = |n: u32| n == 0 || n > limits.side;
        if side(w) || side(h) || u64::from(w) * u64::from(h) > limits.pixels {
            let mega = limits.pixels / 1_000_000;
            let m = format!("{} is {w}x{h}; the limit is {mega} megapixels", a.name);
            return refuse(attach_errors::INVALID, m);
        }
    }
    Ok(())
}

/// The one line a request holds for a picture: `[image NAME WxH; text:
/// TEXT]`, or `; no text found]` without text; the size is left out when
/// it is not known. Line breaks in the text become single spaces. Text
/// over 2,048 bytes is not put in the line: it names the picture's text
/// in the `Attachments` folder.
pub fn image_line(a: &Attachment) -> String {
    picture_line(&attachment_names(&[a])[0], a)
}

/// [`image_line`] for a picture named `folder_name` in the session's
/// `Attachments` folder.
pub(crate) fn picture_line(folder_name: &str, a: &Attachment) -> String {
    let size = match (a.width, a.height) {
        (Some(w), Some(h)) => format!(" {w}x{h}"),
        _ => String::new(),
    };
    let text = a.text.as_deref().map(str::trim).filter(|t| !t.is_empty());
    let said = match text {
        None => "no text found".to_owned(),
        Some(t) if t.len() > ATTACH_INLINE => {
            format!("its text is Attachments/{folder_name}; read it with read_file")
        }
        Some(t) => {
            let one: Vec<&str> = t.split(['\r', '\n']).filter(|l| !l.is_empty()).collect();
            format!("text: {}", one.join(" "))
        }
    };
    format!("[image {}{size}; {said}]", a.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BlobId;

    fn picture(name: &str, bytes: u64) -> Attachment {
        Attachment {
            blob: BlobId::new("b1"),
            name: name.into(),
            media_type: "image/png".into(),
            bytes,
            text: None,
            width: None,
            height: None,
        }
    }

    // T-KIT-02-1
    #[test]
    fn twenty_one_images_are_refused() {
        let items: Vec<Attachment> = (0..21)
            .map(|i| picture(&format!("{i}.png"), 1 << 20))
            .collect();
        let e = check_attachments(&items, &ImageLimits::DEFAULT).unwrap_err();
        assert_eq!(e.code, attach_errors::TOO_MANY);
        assert_eq!(e.message, "at most 20 images a message");
        assert_eq!(
            check_attachments(&items[..20], &ImageLimits::DEFAULT),
            Ok(())
        );
    }

    #[test]
    fn sizes_and_pixels_are_checked_in_order() {
        let big = picture("big.png", 64_000_000);
        let e = check_attachments(&[big], &ImageLimits::DEFAULT).unwrap_err();
        assert_eq!(e.message, "big.png is 61 MB; the limit is 50 MB");
        let five: Vec<Attachment> = (0..5).map(|_| picture("a.png", 48_234_496)).collect();
        let e = check_attachments(&five, &ImageLimits::DEFAULT).unwrap_err();
        assert_eq!(e.message, "images total 230 MB; the limit is 200 MB");
        let mut wide = picture("w.png", 10);
        (wide.width, wide.height) = (Some(9000), Some(9000));
        let e = check_attachments(&[wide], &ImageLimits::DEFAULT).unwrap_err();
        assert_eq!(e.code, attach_errors::INVALID);
        assert_eq!(e.message, "w.png is 9000x9000; the limit is 64 megapixels");
        let mut doc = picture("r.pdf", 1 << 40);
        doc.media_type = "application/pdf".into();
        assert_eq!(check_attachments(&[doc], &ImageLimits::DEFAULT), Ok(()));
    }

    // T-KIT-02-2
    #[test]
    fn text_only_request_line_for_an_image() {
        let mut a = picture("receipt.png", 2_097_152);
        (a.width, a.height) = (Some(1200), Some(1600));
        a.text = Some("TOTAL 42.10".into());
        assert_eq!(
            image_line(&a),
            "[image receipt.png 1200x1600; text: TOTAL 42.10]"
        );
        a.text = Some("A\nB".into());
        assert_eq!(image_line(&a), "[image receipt.png 1200x1600; text: A B]");
        (a.width, a.text) = (None, None);
        assert_eq!(image_line(&a), "[image receipt.png; no text found]");
    }

    #[test]
    fn sizes_read_for_people() {
        assert_eq!(size_text(812), "812 bytes");
        assert_eq!(size_text(48_213), "47 KB");
        assert_eq!(size_text(2048), "2 KB");
    }
}

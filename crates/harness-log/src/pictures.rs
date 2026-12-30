// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! How pictures are placed in a request.
//!
//! A picture attachment reaches the model as an image part, by reference,
//! followed by its text part. A model that reads no images gets the text
//! part alone; one that does gets the newest [`IMAGE_PARTS_KEPT`] image
//! parts of the whole request. A replay reads `vision` from the step, so
//! it needs no model.

use crate::model::{Message, Part};
use harness_core::{Attachment, BlobId, Purpose, StepStart};

/// How many image parts a request keeps: the newest ones.
pub const IMAGE_PARTS_KEPT: usize = 2;

/// What one image part counts for in a token estimate.
pub const IMAGE_PART_TOKENS: u64 = 1_200;

/// Whether an attachment is a picture: its media type starts with `image/`.
pub fn is_picture(a: &Attachment) -> bool {
    a.media_type.starts_with("image/")
}

/// The model parts of an attachment: an image part first when it is a
/// picture, then its text part.
pub(crate) fn attachment_parts(a: &Attachment) -> impl Iterator<Item = Part> {
    let image = is_picture(a).then(|| Part::Image {
        blob: a.blob.clone(),
        name: a.name.clone(),
        media_type: a.media_type.clone(),
        width: a.width.unwrap_or(0),
        height: a.height.unwrap_or(0),
    });
    let text = Part::Attachment {
        name: a.name.clone(),
        media_type: a.media_type.clone(),
        text: a.text.clone().unwrap_or_default(),
    };
    image.into_iter().chain(std::iter::once(text))
}

/// Fit the image parts of `messages` to the model: none without `vision`;
/// with it, the newest `IMAGE_PARTS_KEPT`, counted over the whole request.
/// The attachment's text part always stays.
pub fn place(messages: &mut [Message], vision: bool) {
    let mut left = if vision { IMAGE_PARTS_KEPT } else { 0 };
    for m in messages.iter_mut().rev() {
        keep_newest(&mut m.content, &mut left);
    }
}

/// Whether a step's request keeps image parts: a reply step for a model
/// that reads images. A summary step made from a reply's start does not.
pub(crate) fn sees(start: &StepStart) -> bool {
    start.vision && start.purpose == Purpose::Reply
}

/// The pictures the image parts of `messages` show, in order, inside
/// tool results too.
pub(crate) fn shown(messages: &[Message]) -> Vec<BlobId> {
    fn walk(parts: &[Part], out: &mut Vec<BlobId>) {
        for p in parts {
            match p {
                Part::Image { blob, .. } => out.push(blob.clone()),
                Part::ToolResult { content, .. } => walk(content, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for m in messages {
        walk(&m.content, &mut out);
    }
    out
}

/// How many image parts `messages` hold, inside tool results too.
pub(crate) fn count(messages: &[Message]) -> usize {
    shown(messages).len()
}

/// Twelfths of the image parts a request for `start` would keep of
/// `messages`.
pub(crate) fn kept_twelfths(messages: &[Message], start: &StepStart) -> u64 {
    if !sees(start) {
        return 0;
    }
    count(messages).min(IMAGE_PARTS_KEPT) as u64 * IMAGE_PART_TOKENS * 12
}

/// Drops the image parts of `parts` past the newest `left`, newest first,
/// inside tool results too.
fn keep_newest(parts: &mut Vec<Part>, left: &mut usize) {
    let mut keep = vec![true; parts.len()];
    for (i, p) in parts.iter_mut().enumerate().rev() {
        match p {
            Part::Image { .. } if *left > 0 => *left -= 1,
            Part::Image { .. } => keep[i] = false,
            Part::ToolResult { content, .. } => keep_newest(content, left),
            _ => {}
        }
    }
    let mut k = keep.into_iter();
    parts.retain(|_| k.next().unwrap_or(true));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Role;
    use harness_core::BlobId;

    fn picture(n: u32) -> Attachment {
        Attachment {
            blob: BlobId::new(format!("blob_{n}")),
            name: format!("p{n}.png"),
            media_type: "image/png".into(),
            bytes: 10,
            text: Some(format!("picture {n}")),
            width: Some(4),
            height: Some(3),
        }
    }

    fn request(n: u32) -> Vec<Message> {
        (1..=n)
            .map(|i| Message {
                role: Role::User,
                content: attachment_parts(&picture(i)).collect(),
            })
            .collect()
    }

    fn images(messages: &[Message]) -> Vec<String> {
        messages
            .iter()
            .flat_map(|m| &m.content)
            .filter_map(|p| match p {
                Part::Image { name, .. } => Some(name.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_picture_is_an_image_then_its_text() {
        let parts: Vec<Part> = attachment_parts(&picture(1)).collect();
        assert!(matches!(parts[0], Part::Image { .. }));
        assert!(matches!(parts[1], Part::Attachment { .. }));
        let mut text = picture(1);
        text.media_type = "text/plain".into();
        assert!(!is_picture(&text));
        assert_eq!(attachment_parts(&text).count(), 1);
    }

    #[test]
    fn without_vision_no_image_part_stays() {
        let mut m = request(3);
        place(&mut m, false);
        assert!(images(&m).is_empty());
        assert!(m.iter().all(|m| m.content.len() == 1));
    }

    #[test]
    fn with_vision_the_newest_two_stay() {
        let mut m = request(3);
        place(&mut m, true);
        assert_eq!(images(&m), ["p2.png", "p3.png"]);
        assert_eq!(m[0].content.len(), 1);
    }
}

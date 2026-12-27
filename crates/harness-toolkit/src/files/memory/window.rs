// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reads in [`MemoryFs`] by the text rules of the files contract: a file
//! read whole with its version, display lines read by window, and what
//! counts as text.

use super::super::lines::display_lines;
use super::super::text::thousands;
use super::super::{FsError, FsResult, Opened, Place, Version, Window};
use super::{MemoryFs, Node};
use harness_core::kits::files_errors as code;

/// The largest file a window read takes.
pub(crate) use super::super::WINDOW_MAX;
/// How much of a file decides whether it is text.
const SAMPLE: usize = 8192;

/// Why bytes are not text, or the text and whether it was UTF-16.
pub(crate) fn decode(bytes: &[u8]) -> Result<(String, bool), ()> {
    let le = bytes.starts_with(&[0xFF, 0xFE]);
    if le || bytes.starts_with(&[0xFE, 0xFF]) {
        if bytes.get(2..4) == Some(&[0, 0]) || bytes.len() % 2 == 1 {
            return Err(());
        }
        let units = bytes[2..].chunks(2).map(|c| match le {
            true => u16::from_le_bytes([c[0], c[1]]),
            false => u16::from_be_bytes([c[0], c[1]]),
        });
        let text: Result<String, _> = char::decode_utf16(units).collect();
        return text.map(|t| (t, true)).map_err(|_| ());
    }
    if bytes[..bytes.len().min(SAMPLE)].contains(&0) {
        return Err(());
    }
    String::from_utf8(bytes.to_vec())
        .map(|t| (t, false))
        .map_err(|_| ())
}

impl MemoryFs {
    /// The text of the file at `at`, at most `max` bytes, and its version.
    fn text_of(&self, at: &Place, max: u64) -> FsResult<(String, bool, Version)> {
        let mut s = self.state();
        let path = Self::locate(&s, at)?;
        let key = (at.folder.clone(), path.clone());
        let too_large = |n: u64| {
            FsError::new(
                code::TOO_LARGE,
                format!(
                    "{} is {} bytes; the limit is {}.",
                    at.logical(),
                    thousands(n),
                    thousands(max)
                ),
            )
        };
        let not_text = |why: &str| FsError::new(code::NOT_TEXT, format!("{} {why}", at.logical()));
        let bytes = match Self::node(&s, &at.folder, &path) {
            None => return Err(Self::missing(at)),
            Some(Node::Dir) => {
                let m = format!("{} is a folder. Use list_dir.", at.logical());
                return Err(FsError::new(code::IS_FOLDER, m));
            }
            Some(Node::Special) => return Err(not_text("is not a regular file.")),
            Some(Node::Hollow(n)) if n > max => return Err(too_large(n)),
            Some(Node::File(b)) if b.len() as u64 > max => return Err(too_large(b.len() as u64)),
            Some(Node::File(b)) => b,
            Some(_) => return Err(not_text("is not a text file.")),
        };
        s.opened.push(format!("{}/{path}", at.folder));
        let version = Self::version_of(&s, &key).unwrap_or(Version(String::new()));
        let (text, utf16) = decode(&bytes).map_err(|()| not_text("is not a text file."))?;
        Ok((text, utf16, version))
    }

    pub(super) fn open_now(&self, at: &Place, max: usize) -> FsResult<Opened> {
        let (text, utf16, version) = self.text_of(at, max as u64)?;
        Ok(Opened {
            text,
            version,
            utf16,
        })
    }

    pub(super) fn read_window_now(
        &self,
        at: &Place,
        first: usize,
        max_lines: usize,
        max_bytes: usize,
    ) -> FsResult<Window> {
        let (text, utf16, version) = self.text_of(at, WINDOW_MAX)?;
        let lines = display_lines(&text);
        let total = lines.len();
        let window = |first: usize, picked: &[&str]| Window {
            text: picked.concat(),
            first: if picked.is_empty() { 0 } else { first },
            count: picked.len(),
            total,
            version: version.clone(),
            utf16,
        };
        if first == 0 {
            // The last lines that fit, at most `max_lines`.
            let (mut from, mut bytes) = (total, 0);
            while from > 0 && total - from < max_lines {
                let next = lines[from - 1].len();
                if from < total && bytes + next > max_bytes {
                    break;
                }
                bytes += next;
                from -= 1;
            }
            return Ok(window(from + 1, &lines[from..]));
        }
        if first > total {
            return Ok(window(0, &[]));
        }
        let (mut end, mut bytes) = (first - 1, 0);
        while end < total && end - (first - 1) < max_lines {
            let next = lines[end].len();
            if end >= first && bytes + next > max_bytes {
                break;
            }
            bytes += next;
            end += 1;
        }
        Ok(window(first, &lines[first - 1..end]))
    }

    pub(super) fn version_now(&self, at: &Place) -> FsResult<Option<Version>> {
        let s = self.state();
        let path = Self::locate(&s, at)?;
        Ok(Self::version_of(&s, &(at.folder.clone(), path)))
    }
}

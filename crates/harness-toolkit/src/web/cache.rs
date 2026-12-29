// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The pages one session read lately, so a later part of a page, or a
//! search in it, costs no request. Memory only; per session; bounded by
//! count, age and bytes.

use super::Page;
use harness_core::Millis;
use std::collections::VecDeque;

/// The most pages kept for one session.
pub const CACHE_PAGES: usize = 8;
/// How long a page is kept, in milliseconds.
pub const CACHE_MS: u64 = 15 * 60 * 1000;
/// The most text kept for one session, in bytes.
pub const CACHE_BYTES: usize = 2 * 1024 * 1024;

/// The pages one session read lately, by normal address.
#[derive(Clone, Debug, Default)]
pub struct PageCache {
    pages: VecDeque<(String, Millis, Page)>,
}

impl PageCache {
    /// Keep `page` under `url`, dropping the oldest entries until at most
    /// [`CACHE_PAGES`] entries and [`CACHE_BYTES`] of text are held.
    pub fn put(&mut self, url: &str, now: Millis, page: Page) {
        self.pages.retain(|(u, _, _)| u != url);
        self.pages.push_back((url.to_owned(), now, page));
        let bytes = |p: &VecDeque<(String, Millis, Page)>| -> usize {
            p.iter().map(|(_, _, page)| page.text.len()).sum()
        };
        while self.pages.len() > CACHE_PAGES
            || (self.pages.len() > 1 && bytes(&self.pages) > CACHE_BYTES)
        {
            self.pages.pop_front();
        }
    }

    /// The entry for `url` when it is younger than [`CACHE_MS`]; an older
    /// one is dropped.
    pub fn get(&mut self, url: &str, now: Millis) -> Option<&Page> {
        let i = self.pages.iter().position(|(u, _, _)| u == url)?;
        if self.pages[i].1.saturating_add(CACHE_MS) <= now {
            self.pages.remove(i);
            return None;
        }
        self.pages.get(i).map(|(_, _, p)| p)
    }

    /// How many pages are kept.
    pub fn len(&self) -> usize {
        self.pages.len()
    }

    /// Whether none is kept.
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_and_large_entries_go() {
        let mut c = PageCache::default();
        c.put("a", 0, Page::new("a", "", "x"));
        assert!(c.get("a", CACHE_MS - 1).is_some());
        assert!(c.get("a", CACHE_MS).is_none());
        assert!(c.is_empty());
        let big = "y".repeat(CACHE_BYTES / 2 + 1);
        c.put("b", 0, Page::new("b", "", big.clone()));
        c.put("c", 0, Page::new("c", "", big));
        assert_eq!(c.len(), 1);
        assert!(c.get("c", 1).is_some());
    }
}

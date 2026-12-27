// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second files suite: guarded reads, windows, searches that go on,
//! guarded writes and undos (`docs/kits-files.md`). A backend gives a
//! [`BenchV2`]; a row whose arrangement the bench cannot make is reported
//! as skipped, never as passed.

use super::super::{ChangeId, FileSystem, MemoryFs, Place, Version, WriteOpts};
use super::{at, call, wait, Bench};
use harness_core::Millis;

#[path = "v2_change.rs"]
mod change;
#[path = "v2_find.rs"]
mod find;

/// A moment inside a change at which a bench can interfere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// After the service's existence and version check, before it writes.
    Checked,
    /// After the new content is staged, before it replaces the old.
    Staged,
}

/// What a bench does at that moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Meddle {
    /// Another writer puts a file.
    Put {
        /// The folder id.
        folder: &'static str,
        /// The path inside it.
        path: &'static str,
        /// The text.
        text: &'static str,
    },
    /// The change fails here.
    Fail,
}

/// What the second suite needs beside [`Bench`]. A method that answers
/// `false` or `None` says the backend cannot arrange it; the rows that
/// need it are then reported as skipped, never passed.
pub trait BenchV2: Bench {
    /// Put a file's bytes, making its parents.
    fn put_bytes(&self, folder: &str, path: &str, bytes: &[u8]);
    /// A file's bytes, or `None` when no file is there.
    fn bytes(&self, folder: &str, path: &str) -> Option<Vec<u8>>;
    /// Put a text file with a modification time.
    fn put_at(&self, folder: &str, path: &str, text: &str, modified: Millis);
    /// Put an entry that is not a regular file.
    fn special(&self, folder: &str, path: &str) -> bool;
    /// Make names in the folder compare without letter case.
    fn case_blind(&self, folder: &str) -> bool;
    /// Interfere with the next change at `at`.
    fn meddle(&self, at: Moment, what: Meddle) -> bool;
    /// The paths whose content was read since the last call.
    fn opened(&self) -> Option<Vec<String>>;
    /// Set the walk limits.
    fn walk_limits(&self, entries: u64, seconds: u32) -> bool;
}

impl BenchV2 for MemoryFs {
    fn put_bytes(&self, folder: &str, path: &str, bytes: &[u8]) {
        MemoryFs::put_bytes(self, folder, path, bytes);
    }
    fn bytes(&self, folder: &str, path: &str) -> Option<Vec<u8>> {
        MemoryFs::bytes(self, folder, path)
    }
    fn put_at(&self, folder: &str, path: &str, text: &str, modified: Millis) {
        MemoryFs::put_at(self, folder, path, text, modified);
    }
    fn special(&self, folder: &str, path: &str) -> bool {
        MemoryFs::special(self, folder, path);
        true
    }
    fn case_blind(&self, folder: &str) -> bool {
        MemoryFs::case_blind(self, folder);
        true
    }
    fn meddle(&self, at: Moment, what: Meddle) -> bool {
        MemoryFs::meddle(self, at, what);
        true
    }
    fn opened(&self) -> Option<Vec<String>> {
        Some(MemoryFs::opened(self))
    }
    fn walk_limits(&self, entries: u64, seconds: u32) -> bool {
        MemoryFs::walk_limits(self, entries, seconds);
        true
    }
}

/// What a run did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Rows that ran and passed, in suite order.
    pub ran: Vec<&'static str>,
    /// Rows not run, each with the bench method that said it cannot.
    pub skipped: Vec<(&'static str, &'static str)>,
}

impl Report {
    /// Panics unless every row of the suite is in `ran` or `skipped`, the
    /// skipped rows are exactly `may_skip`, and the canary ran.
    pub fn assert_complete(&self, may_skip: &[&str]) {
        let reader = super::super::docs::READER_ROWS;
        match self.ran.first() == Some(&reader[0]) {
            true => self.check(reader, may_skip),
            false => self.check(ROWS_V2, may_skip),
        }
    }

    /// [`assert_complete`](Self::assert_complete) against `rows`.
    pub fn check(&self, rows: &[&str], may_skip: &[&str]) {
        let canary = rows[0];
        assert!(
            self.ran.contains(&canary),
            "the canary {canary} did not run"
        );
        assert!(!may_skip.contains(&canary), "the canary cannot be skipped");
        for row in rows {
            let ran = self.ran.contains(row);
            let skipped = self.skipped.iter().any(|(r, _)| r == row);
            assert!(ran || skipped, "row {row} neither ran nor was skipped");
            assert_eq!(
                skipped,
                may_skip.contains(row),
                "row {row}: skipped is {skipped}"
            );
        }
    }

    pub(crate) fn row(&mut self, name: &'static str, needs: Option<&'static str>) {
        match needs {
            None => self.ran.push(name),
            Some(method) => self.skipped.push((name, method)),
        }
    }
}

/// One row: its name and the check, which answers the bench method that
/// could not arrange it, or `None` when it ran and passed.
pub(crate) type Row<B> = (&'static str, fn(&B) -> Option<&'static str>);

/// The names of all rows, in order.
pub const ROWS_V2: &[&str] = &[
    "canary_bench_and_service_share_one_store",
    "link_out_of_the_folder_is_refused",
    "window_read_returns_the_asked_lines_of_a_5_mib_file",
    "window_read_of_the_tail_and_past_the_end",
    "a_special_file_is_not_text",
    "a_link_is_listed_as_a_file_row",
    "exact_name_comes_first_and_a_slip_still_finds_it",
    "wildcard_hits_are_newest_first",
    "text_search_ignores_case_and_skips_binary",
    "the_pattern_subset_is_accepted",
    "an_unclosed_group_is_a_bad_pattern",
    "find_goes_on_strictly_after_a_hit",
    "ignored_folder_is_skipped_unless_named",
    "a_link_to_a_folder_is_not_followed",
    "the_walk_stops_at_its_entry_limit",
    "content_search_does_not_open_secret_like_files",
    "nul_past_the_sample_reads_but_does_not_change",
    "utf16_with_a_mark_reads_and_refuses_changes",
    "a_utf8_mark_stays_in_the_text",
    "a_failed_write_leaves_the_old_file",
    "write_if_with_an_old_version_is_stale",
    "write_if_create_never_replaces",
    "two_contents_never_share_a_version",
    "a_write_over_the_size_limit_is_too_large",
    "case_only_rename_is_allowed_on_a_case_blind_store",
    "a_destination_that_appears_is_never_replaced",
    "undo_restores_the_exact_bytes_of_a_crlf_file",
    "undos_out_of_order_are_refused",
];

/// The second suite. `make` gives an empty bench each time. A failed row
/// panics with its name.
pub fn run_v2<B: BenchV2>(make: impl Fn() -> B) -> Report {
    let mut report = Report::default();
    let rows = find::rows::<B>().into_iter().chain(change::rows::<B>());
    for (name, check) in rows {
        let bench = arranged(&make);
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(&bench)));
        match out {
            Ok(needs) => report.row(name, needs),
            Err(e) => std::panic::resume_unwind(Box::new(format!("{name}: {}", reason(&*e)))),
        }
    }
    report
}

fn reason(e: &(dyn std::any::Any + Send)) -> String {
    e.downcast_ref::<String>()
        .cloned()
        .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_default()
}

/// Design (writable, `f1`) and Archive (read only, `f2`) for `chat`.
fn arranged<B: BenchV2>(make: &impl Fn() -> B) -> B {
    let b = make();
    b.link("chat", "f1", "Design", false);
    b.link("chat", "f2", "Archive", true);
    b.link("other", "f3", "Secret", false);
    b.put("f3", "key.txt", "TOP SECRET");
    b
}

/// A place in Design.
fn design(path: &str) -> Place {
    at("chat", "f1", "Design", path)
}

/// Write `text` at `path` through `write_if`.
fn put_if<B: BenchV2>(
    b: &B,
    path: &str,
    text: &str,
    opts: WriteOpts,
    n: u32,
) -> super::super::FsResult<Version> {
    let by: ChangeId = call(n);
    wait(b.write_if(&design(path), text, &opts, &by))
}

fn version<B: FileSystem>(b: &B, path: &str) -> Option<Version> {
    wait(b.version(&design(path))).expect("a version")
}

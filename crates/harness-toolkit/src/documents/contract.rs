// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The contract suite every [`DocumentConverter`] passes. A bench gives
//! the converter, the file service it writes through and the sample
//! files; a bench declines a case only through [`ConvertBench::can`], and
//! the fake declines exactly the cases marked real only.

use super::DocumentConverter;
use crate::files::{ChangeId, FileSystem, Place};
use crate::suite::run_cases;
pub use crate::suite::Report;
use harness_core::contract::wait;
use harness_core::kits::{documents_errors as code, files_errors};
use harness_core::*;
use std::sync::Arc;

/// The sample files a bench provides, each in a writable linked folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocSample {
    /// A markdown file of a few lines.
    Notes,
    /// A workbook with the sheets `Q1` and `Q2`; `Q1` holds the values
    /// `1,000.50` and `Total` in one row.
    Workbook,
    /// A file named like a document that does not convert.
    Broken,
    /// A document over 50 MiB.
    Large,
    /// A pdf file, so a target there exists.
    Taken,
}

/// What the suite needs from a backend.
pub trait ConvertBench {
    /// The converter to test.
    fn converter(&self) -> Arc<dyn DocumentConverter>;
    /// The file service it writes through.
    fn fs(&self) -> Arc<dyn FileSystem>;
    /// Where a sample is.
    fn place(&self, sample: DocSample) -> Place;
    /// From now on, conversions do not finish until killed.
    fn stall(&self);
    /// Whether the bench runs `case`. Yes by default.
    fn can(&self, _case: &str) -> bool {
        true
    }
}

/// The cases, in the order they run.
pub const CASES: &[&str] = &[
    "sheets_lists_names_in_workbook_order",
    "sheets_is_empty_for_a_file_that_is_not_a_workbook",
    "convert_creates_the_target_and_reports_its_bytes",
    "convert_refuses_an_existing_target",
    "convert_refuses_a_protected_target",
    "csv_is_utf8_with_commas_and_values_as_displayed",
    "a_failed_conversion_leaves_no_file",
    "undo_removes_the_new_file",
    "a_source_over_50_mib_is_too_large",
    "the_worker_reaches_no_network",
    "the_worker_sees_only_source_and_target",
    "a_killed_conversion_leaves_no_partial_file",
];

/// The cases a fake declines: they need a real worker.
pub const REAL_ONLY: &[&str] = &[
    "csv_is_utf8_with_commas_and_values_as_displayed",
    "the_worker_reaches_no_network",
    "the_worker_sees_only_source_and_target",
];

/// The change of the suite's call `n`.
fn by(n: u32) -> ChangeId {
    ChangeId {
        session: SessionId::from("ses_contract"),
        call: CallId::from(format!("cal_{n:04}").as_str()),
    }
}

/// `name` in the folder of `sample`.
fn out<B: ConvertBench>(b: &B, sample: DocSample, name: &str) -> Place {
    let at = b.place(sample);
    let dir = at.path.rsplit_once('/').map(|(d, _)| format!("{d}/"));
    Place {
        path: format!("{}{name}", dir.unwrap_or_default()),
        ..at
    }
}

fn exists<B: ConvertBench>(b: &B, at: &Place) -> bool {
    wait(b.fs().stat(at)).expect("stat").is_some()
}

fn case<B: ConvertBench>(b: &B, name: &str) {
    let c = b.converter();
    let convert = |from: DocSample, to: &Place, format: &str, n: u32| {
        let from = b.place(from);
        wait(c.convert(&from, to, format, None, &by(n)))
    };
    match name {
        "sheets_lists_names_in_workbook_order" => {
            let sheets = wait(c.sheets(&b.place(DocSample::Workbook))).expect("sheets");
            assert_eq!(sheets, ["Q1", "Q2"]);
        }
        "sheets_is_empty_for_a_file_that_is_not_a_workbook" => {
            assert!(wait(c.sheets(&b.place(DocSample::Notes)))
                .expect("sheets")
                .is_empty());
        }
        "convert_creates_the_target_and_reports_its_bytes" => {
            let to = out(b, DocSample::Notes, "contract-made.pdf");
            let made = convert(DocSample::Notes, &to, "pdf", 3).expect("converted");
            let entry = wait(b.fs().stat(&to)).expect("stat").expect("the new file");
            assert_eq!(entry.size, made.bytes);
        }
        "convert_refuses_an_existing_target" => {
            let to = b.place(DocSample::Taken);
            let before = wait(b.fs().stat(&to)).expect("stat");
            assert!(convert(DocSample::Notes, &to, "pdf", 4).is_err());
            assert_eq!(wait(b.fs().stat(&to)).expect("stat"), before);
        }
        "convert_refuses_a_protected_target" => {
            let to = out(b, DocSample::Notes, ".vscode/contract-kept.pdf");
            let e = convert(DocSample::Notes, &to, "pdf", 12).unwrap_err();
            assert_eq!(e.code, files_errors::PROTECTED);
            assert!(!exists(b, &to));
        }
        "csv_is_utf8_with_commas_and_values_as_displayed" => {
            let to = out(b, DocSample::Workbook, "contract-q1.csv");
            let from = b.place(DocSample::Workbook);
            wait(c.convert(&from, &to, "csv", Some("Q1"), &by(5))).expect("converted");
            let text = wait(b.fs().read(&to, 1 << 20)).expect("utf-8 text");
            assert!(text.contains("\"1,000.50\",Total\n"), "{text}");
        }
        "a_failed_conversion_leaves_no_file" => {
            let to = out(b, DocSample::Broken, "contract-broken.pdf");
            let e = convert(DocSample::Broken, &to, "pdf", 6).unwrap_err();
            assert_eq!(e.code, code::FAILED);
            assert!(!exists(b, &to));
        }
        "undo_removes_the_new_file" => {
            let to = out(b, DocSample::Notes, "contract-undo.pdf");
            convert(DocSample::Notes, &to, "pdf", 7).expect("converted");
            wait(b.fs().undo(&to.app, &by(7))).expect("undone");
            assert!(!exists(b, &to));
        }
        "a_source_over_50_mib_is_too_large" => {
            let to = out(b, DocSample::Large, "contract-large.pdf");
            let e = convert(DocSample::Large, &to, "pdf", 8).unwrap_err();
            assert_eq!(e.code, code::TOO_LARGE);
        }
        "the_worker_reaches_no_network" | "the_worker_sees_only_source_and_target" => {
            panic!("{name} is checked by the engine's own bench")
        }
        "a_killed_conversion_leaves_no_partial_file" => killed(b),
        other => panic!("no case {other}"),
    }
}

/// A stalled conversion, killed: it ends with an error and leaves nothing.
fn killed<B: ConvertBench>(b: &B) {
    b.stall();
    let c = b.converter();
    let (from, to) = (
        b.place(DocSample::Notes),
        out(b, DocSample::Notes, "contract-killed.pdf"),
    );
    let id = by(11);
    let mut fut = c.convert(&from, &to, "pdf", None, &id);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    assert!(
        fut.as_mut().poll(&mut cx).is_pending(),
        "a stalled conversion waits"
    );
    c.kill(&id.session, &id.call);
    assert!(wait(fut).is_err());
    assert!(!exists(b, &to));
}

/// Run every case the bench can run; a failed case panics with its name.
pub fn run<B: ConvertBench>(bench: &B) -> Report {
    run_cases(CASES, |c| bench.can(c), |c| case(bench, c))
}

#[cfg(test)]
#[path = "contract_tests.rs"]
mod tests;

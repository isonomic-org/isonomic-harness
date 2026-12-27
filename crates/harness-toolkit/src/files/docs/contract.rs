// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The reader suite: what every [`DocumentReader`] gives for known
//! documents. A backend without a sample, or without the kind, reports the
//! row as skipped; the canary never is.

use super::super::contract::{wait, Report};
use super::super::{FsResult, Place, Version};
use super::{DocText, DocumentReader, FakeReader};
use harness_core::kits::files_errors as code;
use harness_core::AppId;

/// The documents a reader suite asks a backend for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sample {
    /// `Hello` on page 1, `World` on page 2.
    TwoPagePdf,
    /// A PDF that needs a password.
    EncryptedPdf,
    /// A file named `.pdf` that does not parse.
    BrokenPdf,
    /// Three pages, the second without text.
    BlankPagePdf,
    /// One sheet `Data` with rows `a b`, `1 2`, `3 4`.
    ThreeRowSheet,
    /// Slides titled `One` and `Two`.
    TwoSlideDeck,
    /// A heading `Title` and a paragraph `Body`.
    HeadingDocument,
}

/// Gives the suite real documents. `None`: the backend has no such file.
pub trait ReaderBench {
    /// Where the sample is, and its state.
    fn sample(&self, which: Sample) -> Option<(Place, Version)>;
}

/// The names of the rows, in order.
pub const READER_ROWS: &[&str] = &[
    "reader_canary_reads_a_two_page_pdf",
    "pdf_text_is_paged_with_page_marks",
    "kinds_are_lower_case_without_a_dot",
    "an_encrypted_document_gives_its_code",
    "a_broken_document_is_not_text",
    "pages_without_text_are_listed",
    "a_sheet_is_tab_separated_under_its_mark",
    "slides_carry_their_marks",
    "a_heading_is_marked",
];

fn doc(text: &str, kind: &str, units: u32, blank: Vec<u32>) -> DocText {
    DocText {
        text: text.into(),
        kind: kind.into(),
        units,
        blank,
        cut: false,
    }
}

fn place(path: &str) -> Place {
    Place {
        app: AppId::from("chat"),
        folder: "f1".into(),
        label: "Design".into(),
        read_only: false,
        path: path.into(),
    }
}

impl ReaderBench for FakeReader {
    fn sample(&self, which: Sample) -> Option<(Place, Version)> {
        let (path, answer): (&str, FsResult<DocText>) = match which {
            Sample::TwoPagePdf => (
                "r.pdf",
                Ok(doc(
                    "== Page 1 ==\nHello\n== Page 2 ==\nWorld\n",
                    "PDF",
                    2,
                    vec![],
                )),
            ),
            Sample::EncryptedPdf => (
                "locked.pdf",
                Err(super::FsError::new(
                    code::ENCRYPTED,
                    "Design/locked.pdf needs a password.",
                )),
            ),
            Sample::BrokenPdf => (
                "broken.pdf",
                Err(super::FsError::new(
                    code::NOT_TEXT,
                    "Design/broken.pdf is not a valid PDF.",
                )),
            ),
            Sample::BlankPagePdf => (
                "blank.pdf",
                Ok(doc(
                    "== Page 1 ==\nOne\n== Page 2 ==\n== Page 3 ==\nThree\n",
                    "PDF",
                    3,
                    vec![2],
                )),
            ),
            Sample::ThreeRowSheet => (
                "s.xlsx",
                Ok(doc(
                    "== Sheet Data ==\na\tb\n1\t2\n3\t4\n",
                    "sheet",
                    1,
                    vec![],
                )),
            ),
            Sample::TwoSlideDeck => (
                "d.pptx",
                Ok(doc(
                    "== Slide 1 ==\nOne\n== Slide 2 ==\nTwo\n",
                    "slides",
                    2,
                    vec![],
                )),
            ),
            Sample::HeadingDocument => {
                ("h.docx", Ok(doc("# Title\nBody\n", "document", 0, vec![])))
            }
        };
        self.script("f1", path, answer);
        Some((place(path), Version("v1".into())))
    }
}

type Check = fn(&dyn DocumentReader, &(Place, Version));

fn extract(r: &dyn DocumentReader, s: &(Place, Version)) -> FsResult<DocText> {
    wait(r.extract(&s.0, &s.1))
}

fn canary(r: &dyn DocumentReader, s: &(Place, Version)) {
    let d = extract(r, s).expect("the two-page PDF reads");
    assert_eq!((d.kind.as_str(), d.units), ("PDF", 2));
    assert_eq!(d.text, "== Page 1 ==\nHello\n== Page 2 ==\nWorld\n");
}

/// The text `read_file` gives for it, by the kit's own page.
// T-FIL-24-1
fn pdf_text_is_paged_with_page_marks(r: &dyn DocumentReader, s: &(Place, Version)) {
    let d = extract(r, s).expect("the two-page PDF reads");
    let text = super::super::tools::document_page(&s.0.logical(), &d, 1, 8192);
    let want = format!("{} (PDF, 2 pages, as text), lines 1 to 4 of 4.\n== Page 1 ==\nHello\n== Page 2 ==\nWorld\n", s.0.logical());
    assert_eq!(text, want);
}

fn kinds(r: &dyn DocumentReader, _: &(Place, Version)) {
    for k in r.kinds() {
        assert!(
            !k.starts_with('.') && k == k.to_lowercase() && !k.is_empty(),
            "{k}"
        );
    }
}

fn encrypted(r: &dyn DocumentReader, s: &(Place, Version)) {
    assert_eq!(
        extract(r, s).expect_err("a password is needed").code,
        code::ENCRYPTED
    );
}

fn broken(r: &dyn DocumentReader, s: &(Place, Version)) {
    assert_eq!(
        extract(r, s).expect_err("it does not parse").code,
        code::NOT_TEXT
    );
}

fn blank(r: &dyn DocumentReader, s: &(Place, Version)) {
    assert_eq!(extract(r, s).expect("it reads").blank, [2]);
}

fn sheet(r: &dyn DocumentReader, s: &(Place, Version)) {
    let d = extract(r, s).expect("it reads");
    assert_eq!(
        (d.text.as_str(), d.kind.as_str(), d.units),
        ("== Sheet Data ==\na\tb\n1\t2\n3\t4\n", "sheet", 1)
    );
}

fn slides(r: &dyn DocumentReader, s: &(Place, Version)) {
    let d = extract(r, s).expect("it reads");
    assert_eq!(d.kind, "slides");
    let marks: Vec<&str> = d
        .text
        .lines()
        .filter(|l| l.starts_with("== Slide"))
        .collect();
    assert_eq!(marks, ["== Slide 1 ==", "== Slide 2 =="]);
}

fn heading(r: &dyn DocumentReader, s: &(Place, Version)) {
    let d = extract(r, s).expect("it reads");
    assert_eq!(
        (d.text.as_str(), d.kind.as_str()),
        ("# Title\nBody\n", "document")
    );
}

/// The reader suite. A failed row panics with its name.
pub fn run_reader(reader: &dyn DocumentReader, bench: &dyn ReaderBench) -> Report {
    let rows: [(&'static str, Sample, Check); 9] = [
        (READER_ROWS[0], Sample::TwoPagePdf, canary),
        (
            READER_ROWS[1],
            Sample::TwoPagePdf,
            pdf_text_is_paged_with_page_marks,
        ),
        (READER_ROWS[2], Sample::TwoPagePdf, kinds),
        (READER_ROWS[3], Sample::EncryptedPdf, encrypted),
        (READER_ROWS[4], Sample::BrokenPdf, broken),
        (READER_ROWS[5], Sample::BlankPagePdf, blank),
        (READER_ROWS[6], Sample::ThreeRowSheet, sheet),
        (READER_ROWS[7], Sample::TwoSlideDeck, slides),
        (READER_ROWS[8], Sample::HeadingDocument, heading),
    ];
    let mut report = Report::default();
    let known = reader.kinds();
    for (i, (name, which, check)) in rows.into_iter().enumerate() {
        let sample = bench.sample(which);
        let ext = sample
            .as_ref()
            .and_then(|s| super::super::kinds::extension(s.0.name()));
        let usable = sample
            .as_ref()
            .filter(|_| ext.as_ref().is_some_and(|e| known.contains(e)));
        match usable {
            Some(s) => {
                let out =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(reader, s)));
                if let Err(e) = out {
                    let why = e.downcast_ref::<String>().cloned().unwrap_or_default();
                    panic!("{name}: {why}");
                }
                report.row(name, None);
            }
            None if i < 3 => panic!("{name}: the bench has no sample this row needs"),
            None => report.row(name, Some("sample")),
        }
    }
    report
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The suite on the fake over the memory store, and its three canaries.

use super::*;
use crate::documents::{Converted, DocError, FakeDocuments};
use crate::files::MemoryFs;
use harness_core::future::BoxFuture;

const NAMES: [(DocSample, &str); 5] = [
    (DocSample::Notes, "notes.md"),
    (DocSample::Workbook, "plan.xlsx"),
    (DocSample::Broken, "broken.docx"),
    (DocSample::Large, "big.docx"),
    (DocSample::Taken, "taken.pdf"),
];

/// The memory store with the samples, and a converter over it.
struct FakeBench {
    fs: Arc<MemoryFs>,
    fake: Arc<FakeDocuments>,
    converter: Arc<dyn DocumentConverter>,
}

fn bench(wrap: Wrap) -> FakeBench {
    let fs = Arc::new(MemoryFs::new());
    fs.link("chat", "f1", "Design", false);
    fs.put("f1", "notes.md", "# Notes\nOne line.\n");
    fs.put_hollow("f1", "plan.xlsx", 4096);
    fs.put_hollow("f1", "broken.docx", 100);
    fs.put_hollow("f1", "big.docx", 61 << 20);
    fs.put("f1", "taken.pdf", "already here");
    let fake = Arc::new(FakeDocuments::new(fs.clone()));
    fake.workbook("Design/plan.xlsx", &["Q1", "Q2"]);
    fake.broken("Design/broken.docx");
    let converter = wrap(fake.clone(), fs.clone());
    FakeBench {
        fs,
        fake,
        converter,
    }
}

impl ConvertBench for FakeBench {
    fn converter(&self) -> Arc<dyn DocumentConverter> {
        self.converter.clone()
    }
    fn fs(&self) -> Arc<dyn FileSystem> {
        self.fs.clone()
    }
    fn place(&self, sample: DocSample) -> Place {
        let (_, name) = NAMES.iter().find(|(s, _)| *s == sample).unwrap();
        Place {
            app: AppId::from("chat"),
            folder: "f1".into(),
            label: "Design".into(),
            read_only: false,
            path: (*name).into(),
        }
    }
    fn stall(&self) {
        self.fake.stall();
    }
    fn can(&self, case: &str) -> bool {
        !REAL_ONLY.contains(&case)
    }
}

#[test]
fn the_fake_passes_all_but_the_real_cases() {
    let report = run(&bench(Box::new(|f, _| f)));
    assert_eq!(report.ran.len(), CASES.len() - REAL_ONLY.len());
    let skipped: Vec<&str> = report.skipped.iter().map(|(c, _)| *c).collect();
    assert_eq!(skipped, REAL_ONLY);
}

/// A broken converter: the fake, with one of its promises dropped.
struct Broken {
    inner: Arc<FakeDocuments>,
    fs: Arc<dyn FileSystem>,
    fault: Fault,
}

#[derive(Clone, Copy)]
enum Fault {
    /// Writes over a target that exists.
    Overwrites,
    /// A failed conversion leaves what it had written.
    LeavesHalf,
    /// Writes the new file under another change than the call's.
    NoKeptChange,
}

type Wrap = Box<dyn FnOnce(Arc<FakeDocuments>, Arc<dyn FileSystem>) -> Arc<dyn DocumentConverter>>;

fn broken(fault: Fault) -> Wrap {
    Box::new(move |inner, fs| Arc::new(Broken { inner, fs, fault }))
}

impl Broken {
    async fn write(&self, to: &Place, create: bool, by: &ChangeId) -> Result<Converted, DocError> {
        let opts = crate::files::WriteOpts {
            create,
            keep: true,
            ..Default::default()
        };
        let wrote = self.fs.write_if(to, "made", &opts, by).await;
        wrote.map_err(|e| DocError::new(e.code, e.message))?;
        Ok(Converted {
            bytes: 4,
            pages: None,
            fonts_replaced: Vec::new(),
        })
    }
}

impl DocumentConverter for Broken {
    fn available(&self) -> bool {
        true
    }
    fn sheets<'a>(&'a self, from: &'a Place) -> BoxFuture<'a, Result<Vec<String>, DocError>> {
        self.inner.sheets(from)
    }
    fn convert<'a>(
        &'a self,
        from: &'a Place,
        to: &'a Place,
        format: &'a str,
        sheet: Option<&'a str>,
        by: &'a ChangeId,
    ) -> BoxFuture<'a, Result<Converted, DocError>> {
        Box::pin(async move {
            let there = matches!(self.fs.stat(to).await, Ok(Some(_)));
            let damaged = from.path.starts_with("broken");
            match self.fault {
                Fault::Overwrites if there => return self.write(to, false, by).await,
                Fault::LeavesHalf if damaged => {
                    let _ = self.write(to, true, by).await;
                }
                Fault::NoKeptChange if !damaged => {
                    return self.write(to, true, &by_other()).await;
                }
                _ => {}
            }
            self.inner.convert(from, to, format, sheet, by).await
        })
    }
    fn kill(&self, session: &SessionId, call: &CallId) {
        self.inner.kill(session, call);
    }
}

/// A change of another call than the suite's.
fn by_other() -> ChangeId {
    ChangeId {
        session: SessionId::from("ses_other"),
        call: CallId::from("cal_9999"),
    }
}

#[test]
#[should_panic(expected = "convert_refuses_an_existing_target")]
fn overwriting_fails() {
    run(&bench(broken(Fault::Overwrites)));
}

#[test]
#[should_panic(expected = "a_failed_conversion_leaves_no_file")]
fn leaving_half_a_file_fails() {
    run(&bench(broken(Fault::LeavesHalf)));
}

#[test]
#[should_panic(expected = "undo_removes_the_new_file")]
fn a_change_not_kept_fails() {
    run(&bench(broken(Fault::NoKeptChange)));
}

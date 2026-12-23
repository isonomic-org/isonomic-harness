// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! How often a reply's request keeps the prefix of the request before it,
//! for each fixture: what a model server's cache can reuse.

use crate::replay::sessions;
use harness_core::*;
use harness_log::view::{HistoryView, ViewOptions};
use std::collections::BTreeMap;
use std::fmt::Write;

/// One fixture's counts.
#[derive(Debug, Default, PartialEq, Eq)]
struct Counts {
    replies: usize,
    changed: usize,
    reasons: BTreeMap<String, usize>,
}

fn count(events: &[SessionEvent]) -> Result<Counts, String> {
    let mut n = Counts::default();
    for (id, resolved) in sessions(events) {
        let mut view = HistoryView::new(id.clone(), ViewOptions::default());
        for e in &resolved? {
            view.apply(e);
            let (Event::StepStart(start), Some(step)) = (&e.event, &e.step) else {
                continue;
            };
            if e.session != id {
                continue;
            }
            view.request(step).map_err(|e| e.to_string())?;
            if start.purpose != Purpose::Reply {
                continue;
            }
            n.replies += 1;
            let report = view.last_report().filter(|r| r.step == *step);
            for reason in report.iter().flat_map(|r| &r.reasons) {
                *n.reasons.entry(format!("{reason:?}")).or_default() += 1;
            }
            n.changed += usize::from(report.is_some_and(|r| r.prefix_changed));
        }
    }
    Ok(n)
}

/// The counts of every fixture as a table.
pub fn table() -> Result<String, String> {
    let mut out =
        "| Fixture | Replies | Prefix changed | Reasons |\n| --- | --- | --- | --- |".to_owned();
    for f in harness_testkit::fixtures::all() {
        let n = count(&f.events).map_err(|e| format!("{}: {e}", f.name))?;
        let reasons: Vec<String> = n.reasons.iter().map(|(r, n)| format!("{r} {n}")).collect();
        let _ = write!(
            out,
            "\n| {} | {} | {} | {} |",
            f.name,
            n.replies,
            n.changed,
            reasons.join(", ")
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_counts_of_a_compacted_thread() {
        let f = harness_testkit::fixtures::compact_request();
        let n = count(&f.events).unwrap();
        let reasons = BTreeMap::from([("Compaction".to_owned(), 1)]);
        assert_eq!((n.replies, n.changed, n.reasons), (15, 1, reasons));
    }
}

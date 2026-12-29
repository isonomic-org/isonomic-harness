// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The search rows.

use super::{app, wait, SearchBench};
use crate::suite::{ctx, run_tool, text_of};
use crate::web::{FakeEgress, Recent, SearchProvider, WebKit};
use harness_core::Value;
use std::sync::Arc;

pub(super) fn canary<S: SearchBench>(s: &Arc<S>) -> Option<&'static str> {
    s.hold(&[(
        "Canary 7f3a",
        "https://canary.example/",
        "canary 7f3a",
        None,
    )]);
    let found = wait(s.search_recent(&app(), "canary 7f3a", 5, None)).expect("a search");
    let first = found.hits.first().map(|h| h.address.as_str());
    assert_eq!(first, Some("https://canary.example/"));
    None
}

// T-WEB-10-2
pub(super) fn recency_and_five<S: SearchBench + 'static>(s: &Arc<S>) -> Option<&'static str> {
    let hits: Vec<(String, String)> = (1..=8)
        .map(|i| (format!("Tea {i}"), format!("https://tea{i}.example/")))
        .collect();
    let held: Vec<_> = hits
        .iter()
        .map(|(t, a)| (t.as_str(), a.as_str(), "About tea.", None))
        .collect();
    s.hold(&held);
    let provider: Arc<dyn SearchProvider> = s.clone();
    let kit = WebKit::new(Arc::new(FakeEgress::new()), Some(provider));
    let tools = kit.tools();
    let tool = tools
        .iter()
        .find(|t| t.spec().name == "web_search")
        .expect("web_search");
    let input = Value::object([("query", "tea".into()), ("recent", "week".into())]);
    let done = run_tool(tool, &input, &ctx(0, false));
    let text = text_of(&done);
    assert!(text.contains("5. Tea 5"), "{text}");
    assert!(!text.contains("6. "), "{text}");
    let last = s.calls().pop().expect("the provider was called");
    assert_eq!((last.0.as_str(), last.2), ("tea", Some(Recent::Week)));
    assert_eq!(last.1, 5);
    assert_eq!(s.calls().len(), 1);
    None
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The page tools' results stay inside the cap whatever a surface lists:
//! the line of open pages has a fixed most length, and a page's text
//! always has room.

use harness_core::future::BoxFuture;
use harness_core::*;
use harness_toolkit::browser::contract::HOME;
use harness_toolkit::browser::{
    browser_kit, Acted, Action, Doc, OpenPage, ScriptedSurface, Surface, Target, View, MAX_PAGES,
};
use harness_toolkit::files::contract::wait;
use harness_toolkit::web::{WebResult, MIN_CAP};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

/// A surface that lists more open pages than a session may have, each
/// with a title and a site as long as they come.
struct Crowded {
    inner: ScriptedSurface,
    listed: usize,
}

impl Surface for Crowded {
    fn open<'a>(
        &'a self,
        session: &'a SessionId,
        url: &'a str,
        page: Option<&'a str>,
    ) -> BoxFuture<'a, WebResult<View>> {
        self.inner.open(session, url, page)
    }

    fn read<'a>(&'a self, session: &'a SessionId, page: &'a str) -> BoxFuture<'a, WebResult<View>> {
        self.inner.read(session, page)
    }

    fn target<'a>(
        &'a self,
        session: &'a SessionId,
        page: &'a str,
        element: Option<&'a str>,
        action: Action,
    ) -> BoxFuture<'a, WebResult<Target>> {
        self.inner.target(session, page, element, action)
    }

    fn act<'a>(
        &'a self,
        at: &'a Target,
        action: Action,
        text: &'a str,
    ) -> BoxFuture<'a, WebResult<Acted>> {
        self.inner.act(at, action, text)
    }

    fn close<'a>(&'a self, session: &'a SessionId, page: &'a str) -> BoxFuture<'a, WebResult<()>> {
        self.inner.close(session, page)
    }

    fn pages(&self, _session: &SessionId) -> Vec<OpenPage> {
        (1..=self.listed)
            .map(|i| OpenPage {
                page: format!("p{i}"),
                title: format!("Page {i} {}", "é".repeat(200)),
                site: format!("{}.example.org", "long-name-".repeat(30)),
            })
            .collect()
    }

    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        self.inner.forget(sessions)
    }
}

fn cx(call: &str, cap: usize) -> ToolCtx {
    ToolCtx {
        session: SessionId::from("s1"),
        app: AppId::from("chat"),
        call: CallId::from(call),
        now: 0,
        child: None,
        result_cap: Some(cap),
        turn: None,
        asker: None,
        approved: false,
    }
}

fn run(tools: &[Arc<dyn Tool>], name: &str, input: &Value, cx: &ToolCtx) -> ToolDone {
    let t = tools.iter().find(|t| t.spec().name == name).unwrap();
    wait(t.access(input, cx).expect("a kit tool resolves")).expect("resolved");
    match wait(t.call(input, cx)) {
        ToolOutput::Done(d) => d,
        ToolOutput::Ask(_) => panic!("page tools never ask"),
    }
}

fn text(d: &ToolDone) -> &str {
    match d.content.first() {
        Some(Block::Text { text }) => text,
        other => panic!("one text block, not {other:?}"),
    }
}

/// With five pages or more listed at the smallest cap, the head and the
/// list once took more than the cap. Now the list names three pages and
/// counts the rest, and every part still carries some of the page.
#[test]
fn a_long_list_of_open_pages_leaves_room_for_the_page() {
    let mut doc = Doc::new(&"A very long title ".repeat(20));
    for i in 0..60 {
        doc = doc.text(&format!("Paragraph {i} {}", "word ".repeat(i % 9)));
    }
    let address = format!("https://long.example.org/{}", "a/".repeat(200));
    for listed in [0, 1, MAX_PAGES, MAX_PAGES + 1, 5, 6, 40, 5000] {
        // A cap under the smallest is raised to it.
        for cap in [16, MIN_CAP, MIN_CAP + 300] {
            let limit = cap.max(MIN_CAP);
            let inner = ScriptedSurface::new();
            inner.serve(&address, doc.clone());
            inner.serve(HOME, Doc::new("Shop"));
            let surface = Arc::new(Crowded { inner, listed });
            let tools = browser_kit(surface.clone());
            let open = Value::object([("url", Value::from(address.as_str()))]);
            let first = run(&tools, "page_open", &open, &cx("c0", cap));
            assert_eq!(first.error, None, "{listed} pages, cap {cap}");
            assert!(text(&first).len() <= limit, "{listed} pages, cap {cap}");

            let whole = wait(surface.read(&SessionId::from("s1"), "p1")).unwrap();
            let mut seen = String::new();
            let mut part = 1u64;
            loop {
                let input =
                    Value::object([("page", Value::from("p1")), ("part", Value::from(part))]);
                let done = run(&tools, "page_read", &input, &cx(&format!("r{part}"), cap));
                let out = text(&done);
                assert!(out.len() <= limit, "{listed} pages: {} bytes", out.len());
                let from = out.match_indices('\n').nth(2).unwrap().0 + 1;
                let to = out.rfind("Open pages:").expect("the list is whole");
                assert!(to > from, "{listed} pages: part {part} carries text");
                seen.push_str(&out[from..to]);
                let foot = &out[to..];
                assert_eq!(foot.matches(" (").count(), listed.min(MAX_PAGES));
                let rest = listed.saturating_sub(MAX_PAGES);
                let counted = foot.ends_with(&format!("; and {rest} more.\n"));
                assert_eq!(counted, rest > 0, "{foot}");
                if out.contains(", the last.\n") {
                    break;
                }
                part += 1;
                assert!(part < 200, "{listed} pages: the parts are of a useful size");
            }
            assert_eq!(seen, whole.text, "{listed} pages, cap {cap}");

            // Closing a page shows the same list, inside the cap.
            let closed = run(
                &tools,
                "page_close",
                &Value::object([("page", Value::from("p1"))]),
                &cx("c9", cap),
            );
            assert!(text(&closed).len() <= limit, "{listed} pages, cap {cap}");
        }
    }
}

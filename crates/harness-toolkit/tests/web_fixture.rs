// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The web and browser fixtures' results are what the tools return.
//! Every recorded call is resolved and run again over the fixtures'
//! seed, in order: its content, meta and error code must match the
//! recorded result, and an approval request must show the scope and
//! preview the tool's access gave. A denied call is resolved and never
//! run.

use harness_core::access::Access;
use harness_core::*;
use harness_testkit::fixtures::{kits_browser, kits_files, kits_web, Fixture};
use harness_toolkit::browser::contract::pages;
use harness_toolkit::browser::{browser_kit, ScriptedSurface, Surface};
use harness_toolkit::files::contract::wait;
use harness_toolkit::files::{FilesKit, MemoryFs};
use harness_toolkit::web::{FakeEgress, FakeSearch, WebKit};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::collections::HashMap;
use std::sync::Arc;

struct World {
    tools: Vec<Arc<dyn Tool>>,
    web: Arc<FakeEgress>,
    search: Arc<FakeSearch>,
    surface: Arc<ScriptedSurface>,
}

fn world() -> World {
    let fs = Arc::new(MemoryFs::new());
    for (id, label, read_only, _) in kits_files::LINKS {
        fs.link("chat", id, label, *read_only);
    }
    for (folder, path, body) in kits_files::SEED {
        fs.put(folder, path, body);
    }
    let web = Arc::new(FakeEgress::new());
    for (url, title, text) in kits_web::PAGES {
        web.serve(url, title, text);
    }
    for (from, to) in kits_web::REDIRECTS {
        web.redirect(from, to);
    }
    let search = Arc::new(FakeSearch::new(kits_web::HITS));
    let surface = Arc::new(ScriptedSurface::new());
    for (url, doc) in pages() {
        surface.serve(url, doc);
    }
    let mut tools = FilesKit::new(fs).tools();
    tools.extend(WebKit::new(web.clone(), Some(search.clone())).tools());
    tools.extend(browser_kit(surface.clone()));
    World {
        tools,
        web,
        search,
        surface,
    }
}

/// Replay a fixture; the number of results checked and of calls denied.
fn replay(fixture: Fixture, w: &World) -> (usize, usize) {
    let tool = |name: &str| w.tools.iter().find(|t| t.spec().name == name).unwrap();
    let mut open: HashMap<CallId, (ToolCall, ToolCtx, Result<Access, ToolDone>)> = HashMap::new();
    let (mut checked, mut denied) = (0, 0);
    let mut offered: Vec<String> = Vec::new();
    for e in fixture.events {
        match e.event {
            Event::StepStart(step) => {
                if let Some(tools) = step.tools {
                    offered = tools.into_iter().map(|t| t.name).collect();
                }
            }
            Event::ToolCall(c) => {
                assert!(offered.contains(&c.tool), "{} was not offered", c.tool);
                let t = tool(&c.tool);
                assert_eq!(c.effects, t.spec().effects, "{}", c.tool);
                let cx = ToolCtx {
                    session: e.session.clone(),
                    app: AppId::from("chat"),
                    call: c.call.clone(),
                    now: 0,
                    child: None,
                    result_cap: Some(kits_web::CAP),
                    turn: None,
                    asker: None,
                    approved: false,
                };
                let access = wait(t.access(&c.input, &cx).unwrap());
                open.insert(c.call.clone(), (c, cx, access));
            }
            Event::ApprovalRequest(a) => {
                let (c, _, access) = &open[a.call.as_ref().unwrap()];
                let access = access.as_ref().expect("only a resolved call asks");
                assert_eq!(a.scope.as_ref(), Some(&access.scope));
                assert_eq!(a.preview, access.preview);
                assert_eq!(a.reversible, Some(access.reversible));
                assert_eq!(a.effects, tool(&c.tool).spec().effects);
                // The three-flag rule offers once; an action on a site
                // offers what its access says.
                let most = match a.rule {
                    ApprovalRule::ActsOutward => access.remember.clone(),
                    _ => Remember::Once,
                };
                assert_eq!(a.remember, Some(most), "{}", c.call.as_str());
            }
            Event::ToolResult(r) => {
                let (c, cx, access) = open.remove(&r.call).expect("a result follows its call");
                if r.outcome == ToolOutcome::Denied {
                    assert!(access.is_ok());
                    denied += 1;
                    continue;
                }
                let done = match access {
                    Err(d) => d,
                    Ok(_) => match wait(tool(&c.tool).call(&c.input, &cx)) {
                        ToolOutput::Done(d) => d,
                        ToolOutput::Ask(_) => panic!("kit tools never ask"),
                    },
                };
                assert_eq!(done.content, r.content, "{}", r.call.as_str());
                assert_eq!(done.meta, r.meta, "{}", r.call.as_str());
                assert_eq!(
                    done.error.map(|e| (e.code, e.message)),
                    r.error.map(|e| (e.code, e.message)),
                    "{}",
                    r.call.as_str()
                );
                checked += 1;
            }
            _ => {}
        }
    }
    assert!(open.is_empty(), "every call has its result");
    (checked, denied)
}

#[test]
fn the_web_fixture_is_what_the_tools_return() {
    let w = world();
    assert_eq!(replay(kits_web(), &w), (6, 1));
    // The private address was never connected to: the redirect's first
    // hop and the two reads of the tea page are all there is.
    let made = w.web.connections();
    assert_eq!(made.len(), 3);
    assert!(made.iter().all(|(host, _)| host == "tea.example.org"));
    // The denied search never reached the provider.
    assert_eq!(w.search.asked(), ["green tea"]);
}

#[test]
fn the_browser_fixture_is_what_the_tools_return() {
    let w = world();
    let fixture = kits_browser();
    let session = fixture.events[0].session.clone();
    assert_eq!(replay(fixture, &w), (7, 1));
    // The session had its own profile; the page is closed.
    assert_eq!(w.surface.profiles(), 1);
    assert!(w.surface.pages(&session).is_empty());
}

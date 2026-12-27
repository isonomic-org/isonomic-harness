// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The frame around every page result: the head lines, the part line,
//! the body and the open pages line, cut to the session's cap.

use super::{PageTool, Shared};
use crate::browser::report::{console_line, console_summary};
use crate::browser::text::{controls, find, Show};
use crate::browser::{Console, View, MAX_PAGES};
use crate::web::parts::{clip, pick};
use crate::web::secret::hide_credentials;
use crate::web::tools::{cap, no_such_part};
use harness_core::{SessionId, Value};
use harness_tools::{ToolCtx, ToolDone};

/// The least a body gets, whatever the head and foot take.
const MIN_BODY: usize = 256;
/// The room every page view keeps for the line above its head, so a
/// page shown in parts by an action is read on by `page_read` from where
/// the action left off.
const LEAD_ROOM: usize = 300;
/// What an empty body says.
const NOTHING: &str = "The page has nothing to show.\n";

/// What one page result shows.
pub(super) struct Framed<'a> {
    /// The line above the head, for an action.
    pub(super) lead: &'a str,
    pub(super) view: &'a View,
    pub(super) show: Show,
    /// Lines of the head after the page's own, like a console summary.
    pub(super) extra_head: String,
    pub(super) body: String,
    /// The part wanted; none for the first.
    pub(super) part: Option<usize>,
    /// Cut into parts (a page view) or shown whole within the cap (a
    /// change report).
    pub(super) parts: bool,
}

impl Shared {
    /// The session's open pages, as every result's last line.
    pub(super) fn open_pages(&self, session: &SessionId) -> String {
        let pages = self.surface.pages(session);
        if pages.is_empty() {
            return "Open pages: none.\n".into();
        }
        let more = match pages.len().saturating_sub(MAX_PAGES) {
            0 => None,
            n => Some(format!("and {n} more")),
        };
        let listed: Vec<String> = pages
            .iter()
            .take(MAX_PAGES)
            .map(|p| {
                let (title, site) = (clip(p.title.trim(), 40), clip(&p.site, 40));
                let signed = self.with(session, |s| s.signed.contains(&p.site));
                let mark = if signed { ", signed in" } else { "" };
                format!("{} {title} ({site}{mark})", clip(&p.page, 8))
            })
            .chain(more)
            .collect();
        format!("Open pages: {}.\n", listed.join("; "))
    }
}

/// The head lines of a page: the page line, the address, then a dialog,
/// refused requests and new console errors when there are any.
pub(super) fn head(view: &View) -> String {
    let loading = if view.loading { " (still loading)" } else { "" };
    let mut out = format!(
        "Page {}: {}{loading}\n{}\n",
        clip(&view.page, 8),
        clip(view.title.trim(), 80),
        clip(&hide_credentials(&view.address), 240)
    );
    if let Some(d) = &view.dialog {
        out.push_str(&format!("Dialog ({}): \"{}\"", d.kind.name(), d.text));
        if let Some(default) = &d.default {
            out.push_str(&format!(" Default: \"{}\"", clip(default, 80)));
        }
        out.push('\n');
    }
    match view.blocked {
        0 => {}
        1 => out.push_str("1 request to a refused address was blocked.\n"),
        n => out.push_str(&format!(
            "{n} requests to refused addresses were blocked.\n"
        )),
    }
    match view.new_errors {
        0 => {}
        1 => out.push_str("1 new console error. Read it with show=console.\n"),
        n => out.push_str(&format!(
            "{n} new console errors. Read them with show=console.\n"
        )),
    }
    out
}

/// The body of a view of the page, narrowed to `find`.
pub(super) fn view_body(show: Show, view: &View, wanted: &str) -> String {
    let body = match show {
        Show::Controls => controls(&view.text),
        _ => view.text.clone(),
    };
    match wanted {
        "" => body,
        w => find(&body, w),
    }
}

/// The head and body of the console view.
pub(super) fn console_view(page: &str, console: &Console, wanted: &str) -> (String, String) {
    if console.lines.is_empty() {
        return (String::new(), "The console is empty.\n".into());
    }
    let mut extra = format!("{}\n", console_summary(page, &console.lines));
    if console.dropped {
        extra.push_str("Older messages were dropped.\n");
    }
    let lines: String = console
        .lines
        .iter()
        .map(|l| format!("{}\n", console_line(l)))
        .collect();
    let body = match wanted {
        "" => lines,
        w => find(&lines, w),
    };
    (extra, body)
}

impl PageTool {
    /// A page result: the frame around a body, with its meta.
    pub(super) fn frame(&self, cx: &ToolCtx, f: Framed<'_>, meta: Vec<(&str, Value)>) -> ToolDone {
        let cap = cap(cx);
        let lead = match f.lead {
            "" => String::new(),
            l => format!("{}\n", clip(l, LEAD_ROOM - 1)),
        };
        let head = format!("{}{}", head(f.view), f.extra_head);
        let foot = self.kit.open_pages(&cx.session);
        let budget = cap
            .saturating_sub(LEAD_ROOM + head.len() + foot.len() + 64)
            .max(MIN_BODY);
        let body = match f.body.is_empty() {
            true => NOTHING.to_owned(),
            false => f.body,
        };
        let (text, line, number, of) = match f.parts {
            true => match pick(&body, budget, f.part) {
                Ok(p) => {
                    let line = match self.name() {
                        "page_read" => p.line.clone(),
                        _ => p.line.replace("Go on with", "Go on with page_read,"),
                    };
                    (p.text.to_owned(), line, p.number, p.of)
                }
                Err(n) => return no_such_part(n),
            },
            false => (clip(&body, budget), String::new(), 1, 1),
        };
        let out = format!("{lead}{head}{line}{text}{foot}");
        let mut done = ToolDone::ok(clip(&out, cap));
        let mut all = vec![
            ("backend", Value::from(self.kit.surface.backend())),
            ("page", Value::from(f.view.page.as_str())),
            ("address", Value::from(f.view.address.as_str())),
        ];
        if f.parts && self.name() != "page_act" {
            all.push(("show", Value::from(f.show.name())));
            all.push(("part", Value::from(number as u64)));
            all.push(("parts", Value::from(of as u64)));
        }
        let mut meta = meta;
        meta.extend(all);
        done.meta = Some(Value::object(meta));
        done
    }
}

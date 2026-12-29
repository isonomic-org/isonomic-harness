// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The result of `page_act`: what changed, then the new lines of the
//! page under their context, or the new page's first part after a
//! navigation.

use super::show::{head, Framed};
use super::PageTool;
use crate::browser::diff::new_lines;
use crate::browser::text::Show;
use crate::browser::{Acted, Target, REPORT_BYTES, REPORT_LINES};
use crate::web::parts::clip;
use crate::web::tools::cap;
use harness_core::Value;
use harness_tools::{ToolCtx, ToolDone};

/// What a download sentence ends with, and what follows it when the
/// session is offered `save_url`.
const NOT_SAVED: &str = "; it was not saved.";
const SAVE_HINT: &str = "; it was not saved. Use save_url to save it.";

impl PageTool {
    /// The change report of an action on `at`.
    pub(super) fn acted(&self, cx: &ToolCtx, at: &Target, action: &str, acted: Acted) -> ToolDone {
        let kit = &self.kit;
        let session = &cx.session;
        let view = &acted.view;
        let mut changed = acted.changed.clone();
        if kit.with(session, |s| s.saves) {
            changed = changed.replace(NOT_SAVED, SAVE_HINT);
        }
        let last = kit.with(session, |s| {
            s.last.insert(view.page.clone(), view.text.clone())
        });
        kit.with(session, |s| {
            s.frames.insert(view.page.clone(), view.frame_sites.clone())
        });
        let meta = vec![
            ("scope", Value::from(at.site.as_str())),
            ("action", Value::from(action)),
            ("navigated", Value::from(acted.navigated)),
        ];
        let Some(before) = last.filter(|_| !acted.navigated) else {
            let framed = Framed {
                lead: &changed,
                view,
                show: Show::Page,
                extra_head: String::new(),
                body: view.text.clone(),
                part: None,
                parts: true,
            };
            return self.frame(cx, framed, meta);
        };
        let diff = new_lines(&before, &view.text, REPORT_BYTES, REPORT_LINES);
        let mut body: String = diff.lines.iter().map(|l| format!("{l}\n")).collect();
        if diff.more > 0 {
            body.push_str(&format!(
                "{} more new lines. Read the page with page_read.\n",
                diff.more
            ));
        }
        let cap = cap(cx);
        let out = format!(
            "{}\n{}{body}{}",
            clip(&changed, 600),
            head(view),
            kit.open_pages(session)
        );
        let mut done = ToolDone::ok(clip(&out, cap));
        let mut all = meta;
        all.extend([
            ("backend", Value::from(kit.surface.backend())),
            ("page", Value::from(view.page.as_str())),
            ("address", Value::from(view.address.as_str())),
        ]);
        done.meta = Some(Value::object(all));
        done
    }
}

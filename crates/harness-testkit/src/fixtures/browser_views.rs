// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! browser-views: one turn that reads two pages again and again. The
//! older views of a page are what compaction trims first.

use super::build::*;
use super::kits_web::*;
use crate::recorder::Recorder;
use harness_core::kits::BROWSER_SPECS;
use harness_core::*;

const NEWS: &str = "https://news.example.org/";
const WEATHER: &str = "https://weather.example.org/";

fn meta(page: &str, address: &str) -> Value {
    Value::object([
        ("scope", Value::from("pages")),
        ("backend", Value::from("host")),
        ("page", Value::from(page)),
        ("address", Value::from(address)),
        ("show", Value::from("page")),
        ("part", Value::from(1u64)),
        ("parts", Value::from(1u64)),
    ])
}

/// A page view whose body is 1,500 bytes: its head lines, then lines of
/// text numbered by `round`.
pub fn view(page: &str, title: &str, address: &str, round: u32) -> String {
    let mut out = format!("Page {page}: {title}\n{address}\n- heading \"{title}\" [level=1]\n");
    let mut n = 0;
    while out.len() < 1_500 {
        n += 1;
        out.push_str(&format!("- text: {title} line {n} of view {round}.\n"));
    }
    out.truncate(1_499);
    out.push('\n');
    out
}

/// A step's call, its page, and the title and address it opens, if any.
type Step = (
    &'static str,
    &'static str,
    Option<(&'static str, &'static str)>,
);

/// The fixture's events.
pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "chat", Profile::Standard);
    r.preset_prompt(&mut s, "You are a helpful assistant.");
    let offered: Vec<ToolSpec> = BROWSER_SPECS.iter().map(|k| k.tool_spec()).collect();
    open(
        &mut r,
        &mut s,
        "Keep an eye on the news and the weather.",
        Some(offered),
        false,
    );
    let head = |page: &str, title: &str, address: &str| {
        format!("Page {page}: {title}\n{address}\n- heading \"{title}\" [level=1]\n")
    };
    let news = object([("url", NEWS)]);
    let opened = head("p1", "News", NEWS);
    ran(
        &mut r,
        &mut s,
        "cal_0001",
        "page_open",
        news,
        &opened,
        meta("p1", NEWS),
    );
    let steps: [Step; 5] = [
        ("cal_0002", "p1", None),
        ("cal_0003", "p2", Some(("Weather", WEATHER))),
        ("cal_0004", "p1", None),
        ("cal_0005", "p2", None),
        ("cal_0006", "p1", None),
    ];
    for (round, (id, page, opens)) in (1..).zip(steps) {
        again(&mut r, &mut s);
        match opens {
            Some((title, address)) => {
                let input = object([("url", address)]);
                let out = head(page, title, address);
                ran(
                    &mut r,
                    &mut s,
                    id,
                    "page_open",
                    input,
                    &out,
                    meta(page, address),
                );
            }
            None => {
                let (title, address) = match page {
                    "p1" => ("News", NEWS),
                    _ => ("Weather", WEATHER),
                };
                let input = object([("page", page)]);
                let out = view(page, title, address, round);
                ran(
                    &mut r,
                    &mut s,
                    id,
                    "page_read",
                    input,
                    &out,
                    meta(page, address),
                );
            }
        }
    }
    close(
        &mut r,
        &mut s,
        "Nothing new in the news; rain is due tonight.",
    );
    r.finish()
}

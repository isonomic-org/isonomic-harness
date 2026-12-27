// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! web-chosen: the person names an address and the model reads it. The
//! result's meta says the person chose it, so a site's crawler rules do
//! not apply, and that holds when the log is loaded again.

use super::build::*;
use super::kits_web::*;
use crate::recorder::Recorder;
use harness_core::kits::WEB_SPECS;
use harness_core::*;

/// The page the person names.
pub const ADDRESS: &str = "https://example.org/a";

/// The page's title and text, as the fake web serves it.
pub const PAGE: (&str, &str) = ("Example", "Hello.\n");

fn meta() -> Value {
    Value::object([
        ("scope", Value::from("pages")),
        ("backend", Value::from("host")),
        ("address", Value::from(ADDRESS)),
        ("part", Value::from(1u64)),
        ("parts", Value::from(1u64)),
        ("chosen_by", Value::from("person")),
        ("redirects", Value::from(0u64)),
        ("cached", Value::from(false)),
        ("cut", Value::from(false)),
    ])
}

/// The fixture's events.
pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "chat", Profile::Standard);
    r.preset_prompt(&mut s, "You are a helpful assistant.");
    let core = WEB_SPECS.iter().filter(|k| k.core);
    let offered: Vec<ToolSpec> = core.map(|k| k.tool_spec()).collect();
    let asks = format!("What does {ADDRESS} say?");
    open(&mut r, &mut s, &asks, Some(offered), false);
    let out = format!("{}\n{ADDRESS}\n{}", PAGE.0, PAGE.1);
    let input = object([("url", ADDRESS)]);
    ran(&mut r, &mut s, "cal_0001", "read_url", input, &out, meta());
    close(&mut r, &mut s, "It says hello.");
    r.finish()
}

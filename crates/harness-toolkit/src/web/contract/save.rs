// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The egress rows on saving into a linked folder. Each is skipped when
//! the bench has no file service.

use super::{app, check, wait, Bench};
use crate::files::{resolve, FileSystem, Place};
use crate::suite::{ctx, run_tool, text_of, Row};
use crate::web::{Chosen, Egress, SiteRules, WebKit};
use harness_core::kits::web_errors as code;
use harness_core::Value;
use std::sync::Arc;

const NEEDS: &str = "save_into";

/// The place `Reports/<name>` and the file service, or `None`.
fn into<B: Bench>(web: &B, name: &str) -> Option<(Arc<dyn FileSystem>, Place)> {
    let fs = web.save_into()?;
    let place = resolve(&app(), &fs.linked(&app()), &format!("Reports/{name}"))
        .expect("the bench links Reports for chat");
    Some((fs, place))
}

/// Run `save_url` itself over the bench.
fn save_url<B: Bench + 'static>(
    web: &Arc<B>,
    fs: Arc<dyn FileSystem>,
    url: &str,
    path: &str,
) -> harness_tools::ToolDone {
    let egress: Arc<dyn Egress> = web.clone();
    let kit = WebKit::with_files(egress, None, Some(fs), None);
    let tools = kit.tools();
    let tool = tools
        .iter()
        .find(|t| t.spec().name == "save_url")
        .expect("save_url is registered over a saving service");
    let input = Value::object([("url", url.into()), ("path", path.into())]);
    run_tool(tool, &input, &ctx(0, true))
}

// T-WEB-13-1
fn writes<B: Bench + 'static>(web: &Arc<B>) -> Option<&'static str> {
    let Some((fs, place)) = into(&**web, "report.pdf") else {
        return Some(NEEDS);
    };
    let url = "https://files.example/report.pdf";
    web.serve_raw(url, Some("application/pdf"), 1_200_000, true);
    let done = save_url(web, fs, url, "Reports/report.pdf");
    assert_eq!(
        text_of(&done),
        "Saved report.pdf (1.2 MB, application/pdf) to Reports/report.pdf."
    );
    assert_eq!(web.saved(&place.folder, &place.path), Some(1_200_000));
    None
}

// T-WEB-13-2
fn over_limit<B: Bench + 'static>(web: &Arc<B>) -> Option<&'static str> {
    let Some((fs, place)) = into(&**web, "big.bin") else {
        return Some(NEEDS);
    };
    let url = "https://files.example/big.bin";
    web.serve_raw(url, Some("application/octet-stream"), 52_428_801, false);
    let done = save_url(web, fs, url, "Reports/big.bin");
    let e = done.error.expect("an error");
    assert_eq!(e.code, code::TOO_LARGE);
    assert_eq!(web.saved(&place.folder, &place.path), None);
    None
}

fn other_site<B: Bench + 'static>(web: &Arc<B>) -> Option<&'static str> {
    let Some((_, place)) = into(&**web, "f.bin") else {
        return Some(NEEDS);
    };
    web.redirect("https://files.example/r", "https://other.example/f");
    web.serve_raw(
        "https://other.example/f",
        Some("application/pdf"),
        100,
        true,
    );
    let at = check(&**web, "https://files.example/r").expect("public");
    let e = wait(web.save(&at, Chosen::Model, &SiteRules::default(), &place))
        .expect_err("another site");
    assert_eq!(e.code, code::REDIRECTED);
    assert_eq!(web.saved(&place.folder, &place.path), None);
    None
}

fn failed<B: Bench + 'static>(web: &Arc<B>) -> Option<&'static str> {
    let Some((_, place)) = into(&**web, "gone.pdf") else {
        return Some(NEEDS);
    };
    web.status("https://files.example/gone.pdf", 500);
    let at = check(&**web, "https://files.example/gone.pdf").expect("public");
    let e =
        wait(web.save(&at, Chosen::Model, &SiteRules::default(), &place)).expect_err("a failure");
    assert_eq!(e.code, code::FAILED);
    assert_eq!(web.saved(&place.folder, &place.path), None);
    None
}

/// The rows, in suite order.
pub(super) fn rows<B: Bench + 'static>() -> Vec<Row<B>> {
    vec![
        (
            "save_writes_the_body_and_reports_size_and_type",
            writes::<B>,
        ),
        ("save_over_the_limit_leaves_no_file", over_limit::<B>),
        ("save_stops_at_another_site", other_site::<B>),
        ("a_failed_save_leaves_no_file", failed::<B>),
    ]
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The row `screen_context`: for each of the twelve sample windows, the
//! bytes of its screen part on the Intel profile and the time to glance,
//! prepare and cut it. Each part is at most the profile's cap.

use harness_core::contract::wait;
use harness_core::{Profile, SessionId};
use harness_senses::screen::fake::ScriptedDesktop;
use harness_senses::screen::Desktop;
use harness_senses::watch::{prepare, screen_cap, screen_part, GlanceAsk};
use std::time::Instant;

/// One window's part: its app, its bytes and the milliseconds it took.
pub struct Row {
    pub app: String,
    pub bytes: usize,
    pub ms: f64,
}

/// The parts of the twelve sample windows on the Intel profile.
pub fn rows() -> Vec<Row> {
    let cap = screen_cap(&Profile::Intel, false);
    let s = SessionId::from("ses_report");
    let rows = ScriptedDesktop::samples().into_iter().map(|win| {
        let app = win.app.name.clone();
        let desk = ScriptedDesktop::new().window(win);
        let began = Instant::now();
        let glance = wait(desk.glance(&s, GlanceAsk::on_ask(&Profile::Intel)));
        let part = glance.map(|g| screen_part(&prepare(g).0, cap).text.len());
        let ms = began.elapsed().as_secs_f64() * 1_000.0;
        Row {
            app,
            bytes: part.unwrap_or(usize::MAX),
            ms,
        }
    });
    rows.collect()
}

/// The row as a table, and whether every part is within the cap.
pub fn table() -> (String, bool) {
    let cap = screen_cap(&Profile::Intel, false);
    let all = rows();
    let ok = all.iter().all(|r| r.bytes <= cap);
    let mut out = format!(
        "screen_context (intel, cap {cap} bytes): {}\n\n| Window | Bytes | ms |\n| --- | --- | --- |\n",
        if ok { "pass" } else { "FAIL" }
    );
    for r in all {
        out.push_str(&format!("| {} | {} | {:.3} |\n", r.app, r.bytes, r.ms));
    }
    (out, ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_prints_the_screen_context_row() {
        // T-LIV-30-3
        let all = rows();
        assert_eq!(all.len(), 12);
        for r in &all {
            assert!(r.bytes <= 1_200, "{}: {} bytes", r.app, r.bytes);
        }
        assert!(table().0.starts_with("screen_context (intel"));
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Cases 1 to 8: what a glance holds, and when a watch takes one.

use super::{hold, on_ask, start, Ran, WatchBench};
use crate::screen::contract::{failed, refused, KEYS, NOTES};
use crate::watch::EyeMark;
use harness_core::future::BoxFuture;
use harness_core::kits::computer_errors::{EXCLUDED_APP, NO_WATCH};
use harness_core::senses::errors::SENSES_UNAVAILABLE;
use harness_core::SessionId;

/// 1: the names show; no ref and no secure value does.
pub(super) fn no_ref(b: &dyn WatchBench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let lines = [
            "button \"Send\" [ref=e7]",
            "textbox \"PIN\" = \"4417\" (secure) [ref=e8]",
        ];
        b.show("Transfer", &lines);
        let g = failed(b.desktop().glance(&s, on_ask(4_096)).await, "glance")?;
        hold(g.text.contains("Send"), "the button's name is not shown")?;
        hold(!g.text.contains("[ref="), "a glance shows a ref")?;
        hold(!g.text.contains("4417"), "a glance shows a secure value")
    })
}

/// 2: at most the cap, cut at a whole line, marked as cut.
pub(super) fn cap(b: &dyn WatchBench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let lines: Vec<String> = (0..200)
            .map(|i| format!("text \"line {i:03} of a long page\""))
            .collect();
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        b.show("Long", &lines);
        let g = failed(b.desktop().glance(&s, on_ask(1_024)).await, "glance")?;
        hold(g.text.len() <= 1_024, "the glance is over its cap")?;
        hold(g.truncated, "a cut glance is not marked as cut")?;
        let bare = |l: &str| l.split(" [ref=").next().unwrap_or(l).to_owned();
        let whole = g.text.lines().all(|l| lines.contains(&bare(l).as_str()));
        hold(whole, "the glance does not end at a whole line")
    })
}

/// 3: the excluded app in front gives no text; a read of it, by its
/// identifier in any case, is refused;
/// a recall gives none of a window excluded after it was kept.
pub(super) fn excluded(b: &dyn WatchBench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let d = b.desktop();
        for app in [KEYS, "ORG.EXAMPLE.KEYS"] {
            refused(d.read(&s, Some(app)).await, EXCLUDED_APP, "read")?;
        }
        start(b, &s).await?;
        b.show("Plans", &["text \"quiet plans\""]);
        b.advance(1_000);
        let mut list = failed(d.exclusions().await, "exclusions")?;
        list.push(NOTES.into());
        failed(d.set_exclusions(list).await, "set_exclusions")?;
        if let Ok(g) = d.recall(&s, 1, None).await {
            hold(
                !g.text.contains("quiet"),
                "a recall gives an excluded window",
            )?;
        }
        let g = failed(d.glance(&s, on_ask(4_096)).await, "glance")?;
        hold(g.excluded, "the glance of an excluded app is not marked")?;
        let empty = g.text.is_empty() && g.window.is_empty() && g.selection.is_none();
        hold(empty, "the glance of an excluded app holds text")
    })
}

/// 4: a watch with no event takes no glance in an hour.
pub(super) fn no_events(b: &dyn WatchBench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        start(b, &s).await?;
        b.advance(3_600_000);
        let n = b.glances();
        hold(n == 0, &format!("{n} glances without an event"))
    })
}

/// 5: a focus change gives one glance; the same text again keeps one.
pub(super) fn one_glance(b: &dyn WatchBench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        start(b, &s).await?;
        b.show("Inbox", &["text \"three new\""]);
        b.advance(300);
        let n = b.glances();
        hold(n == 1, &format!("{n} glances after one focus change"))?;
        b.show("Inbox", &["text \"three new\""]);
        b.advance(1_000);
        let kept = b.ring_len(&s);
        hold(kept == 1, &format!("{kept} kept of one unchanged window"))
    })
}

/// 6: no eye mark, no watch.
pub(super) fn needs_mark(b: &dyn WatchBench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        b.break_indicator();
        match start(b, &s).await {
            Ok(()) => return Err("a watch started without its mark".into()),
            Err(e) if !e.contains(SENSES_UNAVAILABLE) => return Err(e),
            Err(_) => {}
        }
        let shown = failed(b.desktop().indicators().await, "indicators")?;
        hold(shown.eye == EyeMark::None, "the eye shows with no watch")
    })
}

/// 7: watching, paused, watching, none.
pub(super) fn eye(b: &dyn WatchBench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let d = b.desktop();
        let eye = || async { failed(d.indicators().await, "indicators").map(|i| i.eye) };
        start(b, &s).await?;
        hold(eye().await? == EyeMark::Watching, "no eye while watching")?;
        failed(d.pause_watch(&s, u64::MAX).await, "pause_watch")?;
        hold(eye().await? == EyeMark::Paused, "the eye is not paused")?;
        failed(d.resume_watch(&s).await, "resume_watch")?;
        hold(eye().await? == EyeMark::Watching, "no eye after resume")?;
        failed(d.unwatch(&s).await, "unwatch")?;
        hold(eye().await? == EyeMark::None, "the eye stays after unwatch")
    })
}

/// 8: a pause drops the kept glances and takes no new one.
pub(super) fn pause(b: &dyn WatchBench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let d = b.desktop();
        start(b, &s).await?;
        for i in 0..4 {
            b.show(&format!("Page {i}"), &[&format!("text \"page {i}\"")]);
            b.advance(1_000);
        }
        failed(d.pause_watch(&s, u64::MAX).await, "pause_watch")?;
        let before = b.glances();
        for _ in 0..3 {
            b.emit_focus();
            b.advance(1_000);
        }
        hold(b.glances() == before, "a paused watch took a glance")?;
        refused(d.recall(&s, 1, None).await, NO_WATCH, "recall")
    })
}

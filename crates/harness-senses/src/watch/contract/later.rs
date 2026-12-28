// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Cases 9 to 15: recall, the person's list, forgetting, sharing, the
//! restart state, the order of calls, and the product's own overlays.

use super::{hold, on_ask, start, Ran, WatchBench};
use crate::screen::contract::{failed, refused, NOTES};
use crate::watch::{Overlay, ShareState, WatchState};
use harness_core::future::BoxFuture;
use harness_core::kits::computer_errors::{BAD_INPUT, NO_WATCH};
use harness_core::senses::errors::SENSES_NOT_PERMITTED;
use harness_core::SessionId;

/// 9: a glance of three minutes ago comes back without refs; a recall
/// out of range or with no watch is refused.
pub(super) fn recall(b: &dyn WatchBench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let d = b.desktop();
        start(b, &s).await?;
        b.show("Notes", &["button \"Save\" [ref=e3]", "text \"draft\""]);
        b.advance(300);
        b.advance(180_000);
        let g = failed(d.recall(&s, 3, None).await, "recall")?;
        hold(
            g.text.contains("draft"),
            "the recalled glance is not the kept one",
        )?;
        hold(!g.text.contains("[ref="), "a recalled glance shows a ref")?;
        refused(d.recall(&s, 11, None).await, BAD_INPUT, "recall(11)")?;
        failed(d.unwatch(&s).await, "unwatch")?;
        refused(d.recall(&s, 3, None).await, NO_WATCH, "recall")
    })
}

/// 10: a window the list now covers leaves the ring; another stays.
pub(super) fn new_exclusion(b: &dyn WatchBench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let d = b.desktop();
        start(b, &s).await?;
        b.show("Shopping list", &["text \"eggs\""]);
        b.advance(1_000);
        b.show("Bank statement", &["text \"balance\""]);
        b.advance(1_000);
        let mut list = failed(d.exclusions().await, "exclusions")?;
        list.push("title:bank".into());
        failed(d.set_exclusions(list).await, "set_exclusions")?;
        for m in 1..=10 {
            if let Ok(g) = d.recall(&s, m, None).await {
                hold(
                    !g.text.contains("balance"),
                    "an excluded window is recalled",
                )?;
            }
        }
        let g = failed(d.recall(&s, 1, None).await, "recall")?;
        hold(
            g.text.contains("eggs"),
            "a window not covered left the ring",
        )
    })
}

/// 11: forget ends the watch and drops the ring.
pub(super) fn forget(b: &dyn WatchBench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let d = b.desktop();
        start(b, &s).await?;
        b.show("Notes", &["text \"kept\""]);
        b.advance(1_000);
        d.forget(std::slice::from_ref(&s)).await;
        hold(
            d.watch_state(&s).await == WatchState::Off,
            "a watch survives forget",
        )?;
        refused(d.recall(&s, 1, None).await, NO_WATCH, "recall")
    })
}

/// 12: hidden from sharing unless the person shows them; never claimed
/// hidden after that.
pub(super) fn share(b: &dyn WatchBench, _: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let d = b.desktop();
        let first = failed(d.indicators().await, "indicators")?.share;
        hold(
            first != ShareState::Visible,
            "overlays show in a share by default",
        )?;
        let set = failed(d.set_share_visible(true).await, "set_share_visible")?;
        hold(
            set != ShareState::Hidden,
            "shown overlays are claimed hidden",
        )?;
        let now = failed(d.indicators().await, "indicators")?.share;
        hold(
            now != ShareState::Hidden,
            "shown overlays are claimed hidden",
        )
    })
}

/// 13: in the restart state every reading call is refused and says so.
pub(super) fn restart(b: &dyn WatchBench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let d = b.desktop();
        b.set_restart();
        let says = |e: crate::SenseError, what: &str| -> Ran {
            hold(
                e.code == SENSES_NOT_PERMITTED,
                &format!("{what}: {}", e.code),
            )?;
            let restart = e.message.to_lowercase().contains("restart");
            hold(restart, &format!("{what} does not say to restart"))
        };
        match d.glance(&s, on_ask(4_096)).await {
            Ok(_) => return Err("glance answered".into()),
            Err(e) => says(e, "glance")?,
        }
        match d.read(&s, Some(NOTES)).await {
            Ok(_) => return Err("read answered".into()),
            Err(e) => says(e, "read")?,
        }
        let c = harness_core::CaptureId::new("cap_contract");
        match d.watch(&s, &c, std::sync::Arc::new(super::Quiet)).await {
            Ok(_) => return Err("watch answered".into()),
            Err(e) => says(e, "watch")?,
        }
        match d.point(&s, 1, "e1", "here").await {
            Ok(_) => Err("point answered".into()),
            Err(e) => says(e, "point"),
        }
    })
}

/// 14: a second glance starts after the first ended.
pub(super) fn no_overlap(b: &dyn WatchBench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let d = b.desktop();
        let one = failed(d.glance(&s, on_ask(4_096)).await, "glance")?;
        let two = failed(d.glance(&s, on_ask(4_096)).await, "glance")?;
        let end = one.at + u64::from(one.took_ms);
        hold(
            two.at >= end,
            "the second glance began before the first ended",
        )
    })
}

/// 15: a recognised read leaves the product's mark out, or says why not.
pub(super) fn own_overlays(b: &dyn WatchBench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        b.mark("zebra");
        let view = failed(b.desktop().read(&s, Some(NOTES)).await, "read")?;
        match view.overlay {
            Overlay::Excluded => hold(!view.text.contains("zebra"), "the mark is read"),
            Overlay::NotExcluded(why) => hold(!why.is_empty(), "no reason for the mark"),
            Overlay::NotTaken => Err("the read took no capture".into()),
        }
    })
}

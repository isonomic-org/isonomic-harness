// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Queued messages whose turns end as they start are claimed in a loop:
//! the stack does not grow with the number of messages waiting.

mod common;
use common::*;
use harness_core::*;
use harness_loop::*;
use std::sync::{Arc, Mutex};

/// Denies every turn but the first before its first step, and notes how
/// deep the stack is each time.
struct OnlyTheFirst {
    depth: Arc<Mutex<Vec<usize>>>,
}
impl Interceptor for OnlyTheFirst {
    fn pre_step(&mut self, step: &StepInfo) -> Link {
        if step.purpose != Purpose::Reply || !step.first {
            return Link::Pass;
        }
        let here = 0u8;
        let mut depth = self.depth.lock().unwrap();
        depth.push(std::ptr::from_ref(&here) as usize);
        match depth.len() {
            1 => Link::Pass,
            _ => Link::Deny("This workspace takes one message at a time.".into()),
        }
    }
}

/// As many messages as may wait behind a running turn, each refused before
/// its first step. Each is claimed at the same stack depth: claiming one
/// from inside the end of the one before would go deeper every time.
#[test]
fn turns_that_end_at_once_do_not_grow_the_stack() {
    const QUEUED: usize = runtime::INBOX_MAX;
    let mut cfg = Config::new(preset("test"), None, Vec::new());
    cfg.limits.wall_ms = None;
    let mut d = Driver::with(cfg);
    let depth = Arc::new(Mutex::new(Vec::new()));
    d.s.add_link(Box::new(OnlyTheFirst {
        depth: depth.clone(),
    }));
    d.user("First.");
    for n in 0..QUEUED {
        d.user(&format!("Message {n}."));
    }
    d.reply("Done with the first.");
    // The first turn's title, then the queue.
    d.reply("First things");
    let ends: Vec<TurnStop> = d
        .own()
        .iter()
        .filter_map(|e| match &e.event {
            Event::TurnEnd(t) => Some(t.stop.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(ends.len(), QUEUED + 1);
    assert_eq!(ends[0], TurnStop::Done);
    assert!(ends[1..].iter().all(|s| *s == TurnStop::Rejected));
    let depth = depth.lock().unwrap();
    let claimed = &depth[1..];
    assert_eq!(claimed.len(), QUEUED);
    assert!(claimed.iter().all(|d| *d == claimed[0]), "{claimed:?}");
}

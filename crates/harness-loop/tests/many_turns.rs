// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Queued messages whose turns end as they start are claimed in a loop:
//! the stack does not grow with the number of messages waiting.

mod common;
use common::*;
use harness_core::*;
use harness_loop::*;

/// Denies every turn but the first before its first step.
struct OnlyTheFirst {
    seen: usize,
}
impl Interceptor for OnlyTheFirst {
    fn pre_step(&mut self, step: &StepInfo) -> Link {
        if step.purpose != Purpose::Reply || !step.first {
            return Link::Pass;
        }
        self.seen += 1;
        match self.seen {
            1 => Link::Pass,
            _ => Link::Deny("This workspace takes one message at a time.".into()),
        }
    }
}

/// Thousands of messages queued behind a running turn, each refused
/// before its first step. Claiming the next one from inside the end of the
/// one before would need stack frames per message and overflow the small
/// stack this runs on.
#[test]
fn turns_that_end_at_once_do_not_grow_the_stack() {
    const QUEUED: usize = 5_000;
    let run = || {
        let mut cfg = Config::new(preset("test"), None, Vec::new());
        cfg.limits.wall_ms = None;
        let mut d = Driver::with(cfg);
        d.s.add_link(Box::new(OnlyTheFirst { seen: 0 }));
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
    };
    std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}

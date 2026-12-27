// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A cancel and a tool's own answer in every order: one result per call.

mod gated;
use gated::*;
use harness_core::*;
use std::sync::atomic::Ordering::SeqCst;

// T-TLS-12-1
#[test]
fn one_result_per_call_under_cancel_races() {
    let mut seed: u64 = 12;
    let mut next = move |n: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) % n
    };
    for _ in 0..200 {
        let (answer_at, cancel_at) = (next(5_000), next(5_000));
        let (m, go, a, s) = rig(vec![Effect::ReadsPrivateData]);
        m.model.calls(&[("now", "{}")]);
        m.model.text("Fine.");
        let _ = m.block_on(m.host.send(&a, &s, say("Time?")));
        let first = answer_at.min(cancel_at);
        m.advance(first);
        let answered_first = answer_at < cancel_at;
        if answered_first {
            go.store(true, SeqCst);
        } else {
            let _ = m.block_on(m.host.cancel(&a, &s));
        }
        m.advance(answer_at.max(cancel_at) - first + 1);
        if answered_first {
            let _ = m.block_on(m.host.cancel(&a, &s));
        } else {
            go.store(true, SeqCst);
        }
        m.advance(10);
        let r = results(&m, &s);
        assert_eq!(r.len(), 1, "{answer_at} {cancel_at}: {r:?}");
        let want = match answered_first {
            true => ToolOutcome::Ok,
            false => ToolOutcome::Cancelled,
        };
        assert_eq!(r[0].outcome, want, "{answer_at} {cancel_at}");
    }
}

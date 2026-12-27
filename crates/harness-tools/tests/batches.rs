// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Batches: model order kept, a serial call alone, parallel calls together.

use harness_core::*;
use harness_tools::plan_batches;

// T-TLS-10-1
#[test]
fn plan_batches_keeps_order_and_isolates_serial() {
    let mut seed: u64 = 7;
    let mut next = move || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as u32
    };
    for _ in 0..500 {
        let n = (next() % 17) as usize;
        let calls: Vec<(CallId, Concurrency)> = (0..n)
            .map(|i| {
                let class = match next() % 2 {
                    0 => Concurrency::Parallel,
                    _ => Concurrency::Serial,
                };
                (CallId::from(format!("c{i}").as_str()), class)
            })
            .collect();
        let batches = plan_batches(&calls);
        let flat: Vec<CallId> = batches.iter().flatten().cloned().collect();
        let ids: Vec<CallId> = calls.iter().map(|c| c.0.clone()).collect();
        assert_eq!(flat, ids);
        let class = |id: &CallId| calls.iter().find(|c| &c.0 == id).map(|c| c.1.clone());
        let all_parallel =
            |b: &Vec<CallId>| b.iter().all(|id| class(id) == Some(Concurrency::Parallel));
        for b in &batches {
            if b.iter().any(|id| class(id) == Some(Concurrency::Serial)) {
                assert_eq!(b.len(), 1, "a serial call is alone");
            }
        }
        for pair in batches.windows(2) {
            assert!(
                !(all_parallel(&pair[0]) && all_parallel(&pair[1])),
                "{batches:?}"
            );
        }
    }
}

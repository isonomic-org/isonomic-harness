// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The result store suite. `tally` builds the store with small limits
//! (4,096 a result, 65,536 a session); a store that cannot take limits
//! skips the two limit cases under the capability `limits`.

use super::{KeptError, ResultStore};
use harness_core::contract::{wait, Tally};
use harness_core::*;

/// Cases of [`tally`].
pub const CASES: usize = 9;
/// The result limit the suite builds the store with.
pub const SMALL_RESULT: usize = 4_096;
/// The session limit the suite builds the store with.
pub const SMALL_SESSION: usize = 65_536;

/// Run the suite. `make(result_max, session_max)` builds a fresh store;
/// `limits` says whether it honours those numbers.
pub fn tally<S: ResultStore>(make: impl Fn(usize, usize) -> S, limits: bool) -> Tally {
    let (s1, s2) = (SessionId::new("ses_r1"), SessionId::new("ses_r2"));
    let c = |n: usize| CallId::new(format!("c{n}"));
    let fresh = || make(SMALL_RESULT, SMALL_SESSION);
    let mut t = Tally::new();
    t.case("put_then_read_round_trips", || {
        let st = fresh();
        assert_eq!(wait(st.put(&s1, &c(1), "héllo")), Ok(6));
        assert_eq!(wait(st.read(&s1, &c(1))).as_deref(), Ok("héllo"));
    });
    if limits {
        t.case("long_text_is_kept_to_the_limit", || {
            let st = fresh();
            let text = "é".repeat(SMALL_RESULT);
            let kept = wait(st.put(&s1, &c(1), &text)).unwrap();
            assert!(kept <= SMALL_RESULT && kept + 1 >= SMALL_RESULT);
            assert_eq!(wait(st.read(&s1, &c(1))).unwrap().len(), kept);
        });
        t.case("session_limit_drops_oldest_first", || {
            let st = fresh();
            let text = "x".repeat(SMALL_RESULT);
            for n in 0..=SMALL_SESSION / SMALL_RESULT {
                wait(st.put(&s1, &c(n), &text)).unwrap();
            }
            assert_eq!(wait(st.read(&s1, &c(0))), Err(KeptError::Gone));
            assert!(wait(st.read(&s1, &c(1))).is_ok());
        });
    } else {
        t.skip("long_text_is_kept_to_the_limit", "limits");
        t.skip("session_limit_drops_oldest_first", "limits");
    }
    t.case("dropped_result_reads_gone", || {
        let st = make(SMALL_RESULT, SMALL_RESULT);
        let text = "x".repeat(SMALL_RESULT);
        wait(st.put(&s1, &c(1), &text)).unwrap();
        wait(st.put(&s1, &c(2), &text)).unwrap();
        assert_eq!(wait(st.read(&s1, &c(1))), Err(KeptError::Gone));
    });
    t.case("other_session_reads_unknown", || {
        let st = fresh();
        wait(st.put(&s1, &c(1), "private")).unwrap();
        assert_eq!(wait(st.read(&s2, &c(1))), Err(KeptError::Unknown));
    });
    t.case("linked_child_reads_parent", || {
        let st = fresh();
        wait(st.put(&s1, &c(1), "parent's")).unwrap();
        wait(st.link(&s1, &s2, &[c(1)]));
        assert_eq!(wait(st.read(&s2, &c(1))).as_deref(), Ok("parent's"));
    });
    t.case("linked_child_reads_nothing_after_the_fork", || {
        let st = fresh();
        wait(st.put(&s1, &c(1), "before")).unwrap();
        wait(st.put(&s1, &c(2), "after, kept already")).unwrap();
        wait(st.link(&s1, &s2, &[c(1)]));
        wait(st.put(&s1, &c(3), "after")).unwrap();
        assert_eq!(wait(st.read(&s2, &c(1))).as_deref(), Ok("before"));
        assert_eq!(wait(st.read(&s2, &c(2))), Err(KeptError::Unknown));
        assert_eq!(wait(st.read(&s2, &c(3))), Err(KeptError::Unknown));
        assert_eq!(wait(st.read(&s1, &c(3))).as_deref(), Ok("after"));
    });
    t.case("forget_removes_text_and_links", || {
        let st = fresh();
        wait(st.put(&s1, &c(1), "a")).unwrap();
        wait(st.link(&s1, &s2, &[c(1)]));
        wait(st.forget(std::slice::from_ref(&s1)));
        assert_eq!(wait(st.read(&s1, &c(1))), Err(KeptError::Unknown));
        assert_eq!(wait(st.read(&s2, &c(1))), Err(KeptError::Unknown));
    });
    t.case("forget_twice_is_harmless", || {
        let st = fresh();
        wait(st.put(&s1, &c(1), "a")).unwrap();
        wait(st.forget(std::slice::from_ref(&s1)));
        wait(st.forget(std::slice::from_ref(&s1)));
        assert_eq!(wait(st.read(&s1, &c(1))), Err(KeptError::Unknown));
    });
    t
}

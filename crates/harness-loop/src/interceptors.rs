// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Interceptors only tighten. Every link of the chain is asked and the
//! strictest answer wins: deny over ask over pass. No answer turns an ask
//! or a deny into an allow, changes a call's input or decides an
//! approval. A link that panics counts as a deny for that call and stays
//! in the chain.

use crate::{Interceptor, Link};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// What a link that panicked answers.
pub(crate) const PANIC_TEXT: &str = "A safety check failed, so this was not done.";

fn rank(l: &Link) -> u8 {
    match l {
        Link::Deny(_) => 2,
        Link::Ask(_) => 1,
        Link::Pass => 0,
    }
}

/// The strictest of `answers`; the reasons of that rank, in chain order,
/// joined with a blank line. An empty list is a pass.
pub(crate) fn merge(answers: Vec<Link>) -> Link {
    let top = answers.iter().map(rank).max().unwrap_or(0);
    let reasons: Vec<String> = answers
        .into_iter()
        .filter(|a| rank(a) == top)
        .filter_map(|a| match a {
            Link::Deny(r) | Link::Ask(r) => Some(r),
            Link::Pass => None,
        })
        .collect();
    let joined = reasons.join("\n\n");
    match top {
        2 => Link::Deny(joined),
        1 => Link::Ask(joined),
        _ => Link::Pass,
    }
}

/// Ask every link with `ask`, each behind a panic guard, and merge.
pub(crate) fn ask_all(
    links: &mut [Box<dyn Interceptor>],
    mut ask: impl FnMut(&mut dyn Interceptor) -> Link,
) -> Link {
    let answers = links
        .iter_mut()
        .map(|l| {
            let l: &mut dyn Interceptor = l.as_mut();
            catch_unwind(AssertUnwindSafe(|| ask(l)))
                .unwrap_or_else(|_| Link::Deny(PANIC_TEXT.to_owned()))
        })
        .collect();
    merge(answers)
}

/// Outside `pre_tool`, an ask is a deny.
pub(crate) fn strict(link: Link) -> Link {
    match link {
        Link::Ask(r) => Link::Deny(r),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // T-PRM-25-1
    #[test]
    fn the_strictest_answer_wins_with_its_reasons_in_order() {
        let d = |r: &str| Link::Deny(r.into());
        let a = |r: &str| Link::Ask(r.into());
        assert_eq!(merge(vec![]), Link::Pass);
        assert_eq!(merge(vec![Link::Pass, a("x"), Link::Pass]), a("x"));
        assert_eq!(
            merge(vec![a("x"), d("one"), a("y"), d("two")]),
            d("one\n\ntwo")
        );
        assert_eq!(strict(a("x")), d("x"));
        assert_eq!(strict(Link::Pass), Link::Pass);
    }

    // T-PRM-25-2
    #[test]
    fn no_list_of_answers_loosens_its_strictest() {
        let mut seed: u64 = 0x2502;
        for _ in 0..500 {
            let n = (seed % 6) as usize;
            let mut answers = Vec::new();
            for i in 0..n {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                answers.push(match (seed >> 40) % 3 {
                    0 => Link::Pass,
                    1 => Link::Ask(format!("a{i}")),
                    _ => Link::Deny(format!("d{i}")),
                });
            }
            seed = seed.wrapping_add(7);
            let top = answers.iter().map(rank).max().unwrap_or(0);
            assert_eq!(rank(&merge(answers)), top);
        }
    }
}

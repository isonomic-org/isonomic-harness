// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The view against the log walk on every recorded fixture: the request
//! of every step, built from a view that took the events one by one,
//! equals the one rebuilt from the log alone.

use harness_core::*;
use harness_log::history::{request_for, resolve_fork};
use harness_log::view::{HistoryView, ViewOptions};
use std::collections::BTreeMap;

/// Every session of a fixture, resolved (a fork carries its parent's
/// prefix).
fn sessions(events: &[SessionEvent]) -> Vec<(SessionId, Vec<SessionEvent>)> {
    let mut own: BTreeMap<SessionId, Vec<SessionEvent>> = BTreeMap::new();
    for e in events {
        own.entry(e.session.clone()).or_default().push(e.clone());
    }
    fn resolve(
        own: &BTreeMap<SessionId, Vec<SessionEvent>>,
        evs: &[SessionEvent],
    ) -> Vec<SessionEvent> {
        let parent = evs.iter().find_map(|e| match &e.event {
            Event::Forked(f) => Some(f.from.clone()),
            _ => None,
        });
        match parent.and_then(|p| own.get(&p)) {
            Some(p) => resolve_fork(&resolve(own, p), evs).expect("fork point"),
            None => evs.to_vec(),
        }
    }
    own.iter()
        .map(|(id, evs)| (id.clone(), resolve(&own, evs)))
        .collect()
}

#[test]
fn view_oracle_all_fixtures() {
    let mut checked = 0;
    for f in harness_testkit::fixtures::all() {
        for (id, events) in sessions(&f.events) {
            let mut view = HistoryView::new(id.clone(), ViewOptions::default());
            for (i, e) in events.iter().enumerate() {
                view.apply(e);
                let (Event::StepStart(_), Some(step)) = (&e.event, &e.step) else {
                    continue;
                };
                if e.session != id {
                    continue;
                }
                let want = request_for(&events[..=i], step).unwrap();
                let got = view.request(step).unwrap();
                // Equal values have equal bytes; the bytes are compared
                // only when the values differ, to say so.
                if got != want {
                    assert_eq!(got.bytes(), want.bytes(), "{}: step {step}", f.name);
                }
                checked += 1;
            }
            assert!(!view.damaged(), "{}: {id}", f.name);
        }
    }
    assert!(checked > 100, "{checked} steps checked");
}

#[test]
fn anchored_estimate_from_log_equals_view() {
    let mut checked = 0;
    for f in harness_testkit::fixtures::all() {
        for (id, events) in sessions(&f.events) {
            // A view built from the log costs the whole log: on the
            // longest fixture every fortieth step is checked.
            let every = if events.len() > 2_000 { 40 } else { 1 };
            let mut view = HistoryView::new(id.clone(), ViewOptions::default());
            let mut n = 0;
            for (i, e) in events.iter().enumerate() {
                if let (Event::StepStart(s), Some(turn)) = (&e.event, &e.turn) {
                    n += 1;
                    if e.session == id && n % every == 0 {
                        let built = HistoryView::from_log(&events[..i], ViewOptions::default());
                        let built = built.unwrap();
                        let want = built.estimate(turn, s);
                        assert_eq!(view.estimate(turn, s), want, "{}: seq {}", f.name, e.seq);
                        assert_eq!(view.anchor(), built.anchor(), "{}: seq {}", f.name, e.seq);
                        checked += 1;
                    }
                }
                view.apply(e);
            }
        }
    }
    assert!(checked > 100, "{checked} steps checked");
}

#[test]
fn plan_view_all_fixtures() {
    use harness_compact::{plan, plan_view, Config, Probe};
    let config = |budget: u64| Config {
        budget_tokens: budget,
        trim_over_bytes: 1_024,
        head_bytes: 400,
        tail_bytes: 200,
        summaries: true,
        keep_turns: 2,
        context_tokens: None,
        reply_tokens: 1_024,
        low_water: budget * 7 / 10,
        keep_user_tokens: 4_000,
        force: false,
        window_percent: 100,
        bias: 0,
    };
    let mut checked = 0;
    for f in harness_testkit::fixtures::all() {
        for (id, events) in sessions(&f.events) {
            // The plan from the log costs the whole log: on the longest
            // fixture every fortieth step is checked.
            let every = if events.len() > 2_000 { 40 } else { 1 };
            let mut view = HistoryView::new(id.clone(), ViewOptions::default());
            let mut n = 0;
            for (i, e) in events.iter().enumerate() {
                if let (Event::StepStart(s), Some(turn)) = (&e.event, &e.turn) {
                    n += 1;
                    if e.session == id && s.purpose == Purpose::Reply && n % every == 0 {
                        let probe = Probe {
                            rate: Default::default(),
                            session: id.clone(),
                            turn: turn.clone(),
                            start: s.clone(),
                        };
                        for budget in [500, 2_000, 24_000] {
                            let cfg = config(budget);
                            let want = plan(&events[..i], &probe, &cfg);
                            let got = plan_view(&view, &probe, &cfg);
                            assert_eq!(got, want, "{}: seq {}, budget {budget}", f.name, e.seq);
                            checked += 1;
                        }
                    }
                }
                view.apply(e);
            }
        }
    }
    assert!(checked > 300, "{checked} plans checked");
}

/// What lies between two reply steps that may change the earlier
/// request's leading parts.
#[derive(Default)]
struct Between {
    compacted: bool,
    system: bool,
    /// A turn left history, or a newer memory block took an older one's
    /// place.
    reach_back: bool,
}

fn withholds(s: &StepStart) -> bool {
    matches!(
        s.memory_policy,
        Some(MemoryPolicy::Withheld | MemoryPolicy::Off)
    )
}

/// Whether `b` is `a` grown at its end, as a continued reply grows.
fn extends(a: &harness_log::Message, b: &harness_log::Message) -> bool {
    use harness_log::Part;
    let Some((last, head)) = a.content.split_last() else {
        return a.role == b.role;
    };
    if a.role != b.role || b.content.len() < a.content.len() {
        return false;
    }
    let grown = match (last, &b.content[head.len()]) {
        (Part::Text { text: x }, Part::Text { text: y }) => y.starts_with(x.as_str()),
        (x, y) => x == y,
    };
    head == &b.content[..head.len()] && grown
}

#[test]
fn fixtures_keep_prefix() {
    let (mut pairs, mut strict) = (0, 0);
    for f in harness_testkit::fixtures::all() {
        for (id, events) in sessions(&f.events) {
            let mut view = HistoryView::new(id.clone(), ViewOptions::default());
            let mut prev: Option<(harness_log::ModelRequest, bool)> = None;
            let mut between = Between::default();
            // A fresh turn's requests hold it alone, and later ones leave
            // it out.
            let mut fresh = false;
            for e in &events {
                view.apply(e);
                match &e.event {
                    Event::TurnStart(t) if t.fresh => (fresh, between.reach_back) = (true, true),
                    Event::TurnEnd(_) if fresh => (fresh, between.reach_back) = (false, true),
                    Event::Compacted(_) => between.compacted = true,
                    Event::System(s) if s.origin == SystemOrigin::Preset => between.system = true,
                    Event::System(s) if !s.memory.is_empty() => between.reach_back = true,
                    Event::TurnEnd(t)
                        if matches!(t.stop, TurnStop::Rejected | TurnStop::Refused) =>
                    {
                        between.reach_back = true
                    }
                    _ => {}
                }
                let (Event::StepStart(s), Some(step)) = (&e.event, &e.step) else {
                    continue;
                };
                if s.purpose != Purpose::Reply {
                    continue;
                }
                let b = view.request(step).unwrap();
                let at = format!("{}: {id}, step {step}", f.name);
                if let Some((a, held)) = prev.take().filter(|_| !between.compacted) {
                    if !between.system {
                        assert_eq!(a.system, b.system, "{at}");
                    }
                    if s.tools.is_none() {
                        assert_eq!(a.tools, b.tools, "{at}");
                    }
                    if !between.reach_back && held == withholds(s) {
                        let n = a.messages.len();
                        assert!(b.messages.len() >= n, "{at}");
                        let head = n.saturating_sub(1);
                        assert_eq!(a.messages[..head], b.messages[..head], "{at}");
                        if n > 0 && a.messages[head] != b.messages[head] {
                            assert!(a.prefill, "{at}");
                            assert!(extends(&a.messages[head], &b.messages[head]), "{at}");
                        }
                        strict += 1;
                    }
                    pairs += 1;
                }
                prev = Some((b, withholds(s)));
                between = Between::default();
            }
        }
    }
    assert!(
        pairs > 100 && strict > 100,
        "{pairs} pairs, {strict} checked whole"
    );
}

#[test]
fn no_fixture_step_reports_unknown() {
    use harness_log::view::PrefixReason;
    let mut reports = 0;
    for f in harness_testkit::fixtures::all() {
        for (id, events) in sessions(&f.events) {
            let mut view = HistoryView::new(id.clone(), ViewOptions::default());
            for e in &events {
                view.apply(e);
                let (Event::StepStart(s), Some(step)) = (&e.event, &e.step) else {
                    continue;
                };
                if s.purpose == Purpose::Title {
                    continue;
                }
                view.request(step).unwrap();
                let Some(report) = view.last_report().filter(|r| &r.step == step) else {
                    continue;
                };
                let at = format!("{}: {id}, step {step}: {report:?}", f.name);
                assert!(!report.reasons.contains(&PrefixReason::Unknown), "{at}");
                assert_eq!(
                    report.prefix_changed,
                    !report.reasons.is_empty() && report.reasons != [PrefixReason::ContinueEdit],
                    "{at}"
                );
                reports += 1;
            }
        }
    }
    assert!(reports > 100, "{reports} reports");
}

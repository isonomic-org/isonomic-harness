// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Fork points that are not in the parent's log, and tool results without a
//! step id: they are placed next to their call, not at the end.

use harness_core::*;
use harness_log::history::history;
use harness_log::*;
use harness_testkit::fixtures;

fn events(name: &str) -> Vec<SessionEvent> {
    fixtures::by_name(name).expect("a fixture").events
}

/// The sessions of chat-basic: the parent's own events, and one fork's.
fn parent_and_fork() -> (Vec<SessionEvent>, Vec<SessionEvent>) {
    let all = events("chat-basic");
    let fork = all
        .iter()
        .find_map(|e| match &e.event {
            Event::Forked(_) => Some(e.session.clone()),
            _ => None,
        })
        .expect("chat-basic has a fork");
    let parent = all
        .iter()
        .find_map(|e| match &e.event {
            Event::Forked(f) if e.session == fork => Some(f.from.clone()),
            _ => None,
        })
        .unwrap();
    let own = |id: &SessionId| all.iter().filter(|e| &e.session == id).cloned().collect();
    (own(&parent), own(&fork))
}

fn fork_point(child: &[SessionEvent]) -> (SessionId, Seq) {
    child
        .iter()
        .find_map(|e| match &e.event {
            Event::Forked(f) => Some((f.from.clone(), f.at_seq)),
            _ => None,
        })
        .unwrap()
}

#[test]
fn a_fork_takes_its_parent_through_the_point_only() {
    let (parent, child) = parent_and_fork();
    let (_, at) = fork_point(&child);
    let full = resolve_fork(&parent, &child).unwrap();
    let prefix: Vec<_> = parent.iter().take_while(|e| e.seq <= at).cloned().collect();
    assert!(
        prefix.len() < parent.len(),
        "the fork is not at the parent's end"
    );
    assert_eq!(full[..prefix.len()], prefix[..]);
    assert_eq!(full[prefix.len()..], child[..]);
}

#[test]
fn a_fork_point_not_in_the_parent_is_an_error() {
    let (parent, child) = parent_and_fork();
    let (from, at) = fork_point(&child);
    // The parent's log ends before the point.
    let short: Vec<_> = parent.iter().filter(|e| e.seq < at).cloned().collect();
    let err = resolve_fork(&short, &child).unwrap_err();
    assert_eq!(
        err,
        HistoryError::NoForkPoint {
            from: from.clone(),
            at
        }
    );
    assert!(err.to_string().contains(&format!("seq {at} of {from}")));
    // A log that is not a fork is its own history.
    assert_eq!(resolve_fork(&short, &parent).unwrap(), parent);
}

fn without_step(e: &mut SessionEvent) {
    if matches!(e.event, Event::ToolResult(_)) {
        e.step = None;
    }
}

#[test]
fn results_without_a_step_join_their_calls_step_while_it_is_open() {
    let log = events("tool-heavy");
    let want = history(&log, None);
    let mut bare = log.clone();
    bare.iter_mut().for_each(without_step);
    // Three parallel calls answered out of order are still one message in
    // call order, right after their assistant message.
    assert_eq!(history(&bare, None), want);
}

#[test]
fn a_result_after_its_step_ended_stands_where_it_is() {
    let log = events("tool-heavy");
    let want = history(&log, None);
    // The only result of a one-call step, without its step id and after
    // that step's end: it still comes before the next step's messages.
    let at = log
        .iter()
        .position(|e| matches!(&e.event, Event::ToolResult(r) if r.call.as_str() == "cal_0004"))
        .unwrap();
    assert!(matches!(log[at + 1].event, Event::StepEnd(_)));
    let mut moved = log.clone();
    let mut result = moved.remove(at);
    without_step(&mut result);
    moved.insert(at + 1, result);
    assert_eq!(history(&moved, None), want);
    // So does a result whose call is unknown: before the next message, not
    // after the rest of the history.
    let mut loose = log.clone();
    let mut stray = log[at].clone();
    without_step(&mut stray);
    if let Event::ToolResult(r) = &mut stray.event {
        r.call = CallId::from("cal_9999");
    }
    loose.insert(at + 2, stray);
    let got = history(&loose, None);
    assert_eq!(got.len(), want.len() + 1);
    let i = got
        .iter()
        .position(|m| {
            m.content
                .iter()
                .any(|p| matches!(p, Part::ToolResult { call, .. } if call.as_str() == "cal_9999"))
        })
        .unwrap();
    assert!(i < got.len() - 1, "the stray result is not at the end");
    assert_eq!(got[..i], want[..i]);
    assert_eq!(got[i + 1..], want[i..]);
}

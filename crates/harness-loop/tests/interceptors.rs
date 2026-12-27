// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Interceptors only tighten: every link is asked, the strictest answer
//! wins, an ask adds its reason to the card, and a link that panics is a
//! deny for that call only.

mod common;
use common::*;
use harness_core::*;
use harness_loop::*;

fn results(d: &Driver) -> Vec<ToolResult> {
    d.own()
        .iter()
        .filter_map(|e| match &e.event {
            Event::ToolResult(r) => Some(r.clone()),
            _ => None,
        })
        .collect()
}

fn driver() -> Driver {
    let tools = vec![
        spec("lookup", ToolKind::Engine, &[], Concurrency::Parallel),
        spec(
            "send_email",
            ToolKind::Client,
            &[Effect::ActsOutward],
            Concurrency::Serial,
        ),
    ];
    Driver::with_profile(Config::new(preset("test"), None, tools), Profile::Intel)
}

struct Answers(&'static str, Link);

impl Interceptor for Answers {
    fn pre_tool(&mut self, call: &ToolCall) -> Link {
        if call.tool == self.0 {
            self.1.clone()
        } else {
            Link::Pass
        }
    }
}

struct PanicsOnce(bool);

impl Interceptor for PanicsOnce {
    fn pre_tool(&mut self, _: &ToolCall) -> Link {
        if !self.0 {
            self.0 = true;
            panic!("the check broke");
        }
        Link::Pass
    }
}

// T-PRM-25-2 (through the loop): a pass after a deny does not loosen it
#[test]
fn every_link_is_asked_and_a_deny_beats_a_later_pass() {
    let mut d = driver();
    d.s.add_link(Box::new(Answers("lookup", Link::Ask("Look twice.".into()))));
    d.s.add_link(Box::new(Answers(
        "lookup",
        Link::Deny("No lookups.".into()),
    )));
    d.s.add_link(Box::new(Answers("lookup", Link::Pass)));
    d.user("Look it up.");
    d.call_tools(&[("lookup", r#"{"q":"x"}"#)]);
    let r = results(&d).pop().unwrap();
    assert_eq!(r.outcome, ToolOutcome::Denied);
    assert_eq!(r.error.as_ref().unwrap().code, "interceptor.denied");
    assert!(d.runs.is_empty());
    d.check();
}

#[test]
fn an_ask_puts_its_reason_on_the_card_and_keeps_the_rule() {
    let mut d = driver();
    d.s.add_link(Box::new(Answers(
        "send_email",
        Link::Ask("This address is new.".into()),
    )));
    d.user("Send it.");
    d.call_tools(&[("send_email", r#"{"to":"b"}"#)]);
    let req = d
        .last_of(|e| match e {
            Event::ApprovalRequest(a) => Some(a.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(req.rule, ApprovalRule::ActsOutward);
    let last = req.preview.last().unwrap();
    assert_eq!(
        (last.label.as_str(), last.value.as_str()),
        ("Warning", "This address is new.")
    );
}

// T-PRM-25-3
#[test]
fn a_link_that_panics_denies_that_call_only() {
    let mut d = driver();
    d.s.add_link(Box::new(PanicsOnce(false)));
    d.user("Look it up twice.");
    d.call_tools(&[("lookup", r#"{"q":"x"}"#)]);
    let r = results(&d).pop().unwrap();
    assert_eq!(r.outcome, ToolOutcome::Denied);
    assert_eq!(
        r.content,
        vec![Block::text("A safety check failed, so this was not done.")]
    );
    d.call_tools(&[("lookup", r#"{"q":"y"}"#)]);
    assert_eq!(d.runs.len(), 1, "the next call is judged as usual");
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Text notices: queued ones are written before the next reply step, a
//! few at a time, and the stale list notice comes from the log alone.

mod common;
use common::*;
use harness_core::*;
use harness_loop::notice::{Notice, NOTICES_PER_STEP, STALE_LIST};
use harness_loop::*;

fn notices(d: &Driver) -> Vec<(Seq, String, bool)> {
    let own = d.own();
    let found = own.iter().filter_map(|e| match &e.event {
        Event::System(s) if s.origin == SystemOrigin::Notice => {
            Some((e.seq, s.text.clone(), s.untrusted))
        }
        _ => None,
    });
    found.collect()
}

fn step_starts(d: &Driver) -> Vec<Seq> {
    let own = d.own();
    let found = own.iter().filter_map(|e| match &e.event {
        Event::StepStart(s) if s.purpose == Purpose::Reply => Some(e.seq),
        _ => None,
    });
    found.collect()
}

#[test]
fn a_queued_notice_waits_for_a_turn_and_comes_before_its_first_step() {
    let mut d = Driver::new(vec![]);
    let n = Notice {
        text: "Background command p1 ended: exit 0.".into(),
        untrusted: true,
    };
    d.send(Input::TextNotice(n.clone()));
    assert!(notices(&d).is_empty(), "a notice never opens a turn");
    assert!(!d.s.flags().untrusted);
    d.user("hello");
    let written = notices(&d);
    assert_eq!(written.len(), 1);
    assert!(written[0].0 < step_starts(&d)[0] && written[0].2);
    assert!(d.s.flags().untrusted, "the notice set the untrusted flag");
    let all = texts(&d.last_request().messages);
    let line = format!("[Notice] {}", n.text);
    assert_eq!(all.iter().filter(|t| **t == line).count(), 1, "{all:?}");
    d.reply("Hi.");
    d.check();
}

#[test]
fn at_most_four_notices_go_before_one_step() {
    let now = spec("now", ToolKind::Engine, &[], Concurrency::Parallel);
    let mut d = Driver::new(vec![now]);
    for i in 0..6 {
        d.send(Input::TextNotice(Notice::plain(format!("notice {i}"))));
    }
    d.user("What time is it?");
    assert_eq!(notices(&d).len(), NOTICES_PER_STEP);
    d.call_tools(&[("now", "{}")]);
    let call = d.runs.last().unwrap().0.call.clone();
    d.tool_ok(&call, "04:00");
    let texts: Vec<String> = notices(&d).into_iter().map(|n| n.1).collect();
    let want: Vec<String> = (0..6).map(|i| format!("notice {i}")).collect();
    assert_eq!(texts, want, "the rest come before the next step, in order");
    d.reply("It is 04:00.");
    d.check();
}

// T-AGT-12-2
#[test]
fn stale_notice_after_twelve_steps() {
    let todo = spec("todo", ToolKind::Engine, &[], Concurrency::Serial);
    let mut d = Driver::new(vec![todo]);
    d.user("Remember to send the report.");
    d.call_tools(&[("todo", r#"{"action":"add","item":"Send the report"}"#)]);
    let call = d.runs.last().unwrap().0.call.clone();
    d.tool_ok(&call, "Added.");
    d.reply("Noted.");
    d.reply("The report"); // the title step
    let steps_since = |d: &Driver| harness_core::lists::steps_since_list_call(d.s.events());
    while steps_since(&d) < 12 {
        assert!(
            notices(&d).is_empty(),
            "{:?} at {}",
            notices(&d),
            steps_since(&d)
        );
        d.user("Go on.");
        d.reply("Going on.");
    }
    d.user("Go on.");
    let written = notices(&d);
    assert_eq!(written.len(), 1);
    assert!(written[0].1.starts_with(STALE_LIST), "{}", written[0].1);
    assert!(written[0].1.ends_with("1. [ ] Send the report"));
    d.reply("Going on.");
    // Planning step 13 writes none: the count restarted at the notice.
    d.user("Go on.");
    assert_eq!(notices(&d).len(), 1);
    d.reply("Done.");
    d.check();
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The person's own controls over a session's processes: the list, a
//! stop, a look, and typing a secret the model never sees.

mod shell_bench;
use harness_core::process::{ProcessStopped, ProcessTyped, StoppedBy};
use harness_core::*;
use harness_host::user_actions::Target;
use harness_host::*;
use harness_policy::UserActionToken;
use harness_toolkit::shell::Limits;
use shell_bench::*;

fn typing(b: &Bench, s: &SessionId) -> UserActionToken {
    let target = Target::ProcessInput {
        process: "p1".into(),
    };
    b.m.scopes.mint_for(&b.shell, s, target)
}

// T-SHL-23-1
#[test]
fn a_persons_stop_ends_the_process_and_is_recorded() {
    let b = bench();
    let s = b.create(&b.a);
    b.run(&s, "make serve", "");
    let rows = b.m.block_on(b.m.host.processes(&b.shell, &s)).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].id.as_str(), rows[0].folder.as_str()),
        ("p1", "Design")
    );
    assert!(rows[0].running && !rows[0].asks_secret);
    let seen = b.m.block_on(b.m.host.read_process(&b.shell, &s, "p1", 10));
    assert_eq!(seen.unwrap(), "listening\n", "a look moves nothing");
    b.m.block_on(b.m.host.stop_process(&b.shell, &s, "p1"))
        .unwrap();
    assert_eq!(b.exec.stops().len(), 1);
    let last = b.m.log(&s).pop().unwrap().event;
    let stopped = ProcessStopped {
        process: "p1".into(),
        by: StoppedBy::Person,
    };
    assert_eq!(last, Event::ProcessStopped(stopped));
    let rows = b.m.block_on(b.m.host.processes(&b.shell, &s)).unwrap();
    assert!(rows.is_empty());
    let again = b.m.block_on(b.m.host.stop_process(&b.shell, &s, "p1"));
    assert_eq!(again, Err(HostError::NotFound));
    // The model is told who stopped it.
    b.calls(&s, "process_read", "{\"process\":\"p1\"}");
    assert_eq!(b.results(&s).last().unwrap(), "The person stopped p1.");
}

// T-SHL-23-3
#[test]
fn another_app_cannot_list_or_stop() {
    let b = bench();
    let s = b.create(&b.a);
    b.run(&s, "make serve", "");
    let input = Input {
        content: vec![Block::text("Hi")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    let any = b.m.block_on(b.m.host.send(&b.b, &s, input)).unwrap_err();
    let listed = b.m.block_on(b.m.host.processes(&b.b, &s));
    assert_eq!(listed, Err(any.clone()));
    let stopped = b.m.block_on(b.m.host.stop_process(&b.b, &s, "p1"));
    assert_eq!(stopped, Err(any.clone()));
    let looked = b.m.block_on(b.m.host.read_process(&b.b, &s, "p1", 4096));
    assert_eq!(looked, Err(any));
    assert!(b.exec.stops().is_empty());
    assert!(b.exec.peeks().is_empty());
}

// T-SHL-22-2
#[test]
fn typing_needs_a_user_action_token_of_the_session() {
    let b = bench();
    let s1 = b.create(&b.a);
    let s2 = b.create(&b.a);
    b.run(&s1, "sudo -k ls", ",\"input\":true");
    let rows = b.m.block_on(b.m.host.processes(&b.shell, &s1)).unwrap();
    assert!(rows[0].asks_secret && rows[0].takes_input);
    let before = b.m.log(&s1).len();
    let other = typing(&b, &s2);
    let none = UserActionToken("ua-0-0".into());
    for token in [other, none] {
        let typed = b.m.host.type_to_process(&b.shell, &s1, "p1", "pw", &token);
        assert_eq!(b.m.block_on(typed), Err(HostError::MissingUserAction));
    }
    assert!(b.exec.writes().is_empty());
    assert_eq!(b.m.log(&s1).len(), before);
    let token = typing(&b, &s1);
    let hidden =
        b.m.host
            .type_to_process(&b.shell, &s1, "p1", "pw\u{200b}", &token);
    assert!(matches!(
        b.m.block_on(hidden),
        Err(HostError::InvalidInput(_))
    ));
    let long = "x".repeat(TYPED_MAX + 1);
    let typed = b.m.host.type_to_process(&b.shell, &s1, "p1", &long, &token);
    assert!(matches!(
        b.m.block_on(typed),
        Err(HostError::InvalidInput(_))
    ));
}

// T-SHL-22-3
#[test]
fn a_typed_secret_is_nowhere_in_the_log() {
    let b = bench();
    let s = b.create(&b.a);
    b.run(&s, "sudo -k ls", ",\"input\":true");
    let token = typing(&b, &s);
    let typed =
        b.m.host
            .type_to_process(&b.shell, &s, "p1", "hunter2secret", &token);
    b.m.block_on(typed).unwrap();
    let typed = ProcessTyped {
        process: "p1".into(),
        chars: 13,
    };
    assert!(b
        .m
        .log(&s)
        .iter()
        .any(|e| e.event == Event::ProcessTyped(typed.clone())));
    b.calls(&s, "process_read", "{\"process\":\"p1\"}");
    let read = b.results(&s).pop().unwrap();
    assert!(read.ends_with("New output:\nok\n"), "{read}");
    assert!(!b.log_text(&s).contains("hunter2secret"));
    let requests = b.m.model.requests.lock().unwrap();
    for r in requests.iter() {
        let text = String::from_utf8_lossy(&r.bytes()).into_owned();
        assert!(!text.contains("hunter2secret"));
    }
}

#[test]
fn listing_processes_keeps_no_silent_process_alive() {
    let b = bench();
    b.exec.set_limits(Limits {
        silence_s: 10,
        ..Limits::DEFAULT
    });
    let s = b.create(&b.a);
    b.run(&s, "make serve", "");
    for _ in 0..3 {
        b.exec.advance(4_000);
        b.m.block_on(b.m.host.processes(&b.shell, &s)).unwrap();
    }
    let rows = b.m.block_on(b.m.host.processes(&b.shell, &s)).unwrap();
    assert!(
        !rows[0].running,
        "ended for silence: the list is no activity"
    );
    assert!(b.exec.peeks().is_empty());
}

#[test]
fn a_stop_that_failed_is_not_the_persons() {
    let b = bench();
    let s = b.create(&b.a);
    b.run(&s, "make serve", "");
    b.exec.stop_fails(true);
    let stopped = b.m.block_on(b.m.host.stop_process(&b.shell, &s, "p1"));
    assert!(matches!(stopped, Err(HostError::InvalidInput(_))));
    let by_person = |e: &SessionEvent| matches!(e.event, Event::ProcessStopped(_));
    assert!(!b.m.log(&s).iter().any(by_person));
    b.exec.stop_fails(false);
    b.calls(&s, "process_stop", "{\"process\":\"p1\"}");
    let said = b.results(&s).pop().unwrap();
    assert!(said.starts_with("Stopped process p1."), "{said}");
    b.calls(&s, "process_read", "{\"process\":\"p1\"}");
    let read = b.results(&s).pop().unwrap();
    assert!(!read.contains("person"), "the model stopped it: {read}");
}

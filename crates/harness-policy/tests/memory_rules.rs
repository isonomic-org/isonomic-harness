// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The memory rules, in their order: memory on and the tool offered, the
//! text and the place writable by the session's class, the never-store
//! detectors, the evidence rule, then the ask after untrusted content.

use harness_core::*;
use harness_memory::evidence::said;
use harness_memory::{MemoryKind, Place};
use harness_policy::memory::*;
use harness_policy::Flags;

fn session() -> SessionId {
    SessionId::from("ses_0001")
}

fn event(seq: Seq, turn: &str, event: Event) -> SessionEvent {
    SessionEvent {
        session: session(),
        seq,
        at: 0,
        turn: Some(TurnId::from(turn)),
        step: None,
        event,
    }
}

/// The person's messages, each in a turn of its own that they caused.
fn told(messages: &[(Seq, &str)]) -> Vec<SessionEvent> {
    let mut out = Vec::new();
    for (seq, text) in messages {
        let turn = format!("t{seq}");
        let start = TurnStart {
            cause: Cause::User,
            wake: None,
            capture: None,
            fresh: false,
        };
        out.push(event(seq * 100, &turn, Event::TurnStart(start)));
        let user = User {
            content: vec![Block::text(*text)],
        };
        out.push(event(*seq, &turn, Event::User(user)));
    }
    out
}

fn interactive() -> MemoryAccess {
    let read = vec![
        Place::user(),
        Place::app("chat", None),
        Place::agent("chat/helper"),
    ];
    MemoryAccess {
        app: AppId::from("chat"),
        write: writable(&SessionClass::Interactive, &read),
        read,
        agent: Some("chat/helper".into()),
        tools: TOOLS.iter().map(|t| t.to_string()).collect(),
        search_limit: 5,
        ..MemoryAccess::default()
    }
}

fn input(pairs: &[(&str, &str)]) -> Value {
    Value::object(pairs.iter().map(|(k, v)| (*k, Value::from(*v))))
}

const SAID: &str = "By the way, our club meets on the first Thursday of each month.";

fn write_call(text: &str, quote: &str) -> Value {
    input(&[("text", text), ("quote", quote)])
}

fn code(r: Result<Change, Refusal>) -> &'static str {
    r.err().map_or("ok", |e| e.code)
}

fn write_of(r: Result<Change, Refusal>) -> WriteRequest {
    match r {
        Ok(Change::Write(w)) => w,
        other => panic!("a write: {other:?}"),
    }
}

#[test]
fn a_write_with_the_persons_words_passes() {
    let events = told(&[(3, SAID)]);
    let call = write_call(
        "The book club meets on the first Thursday of each month.",
        "our club meets on the FIRST Thursday  of each month",
    );
    let w = write_of(precheck(WRITE, &call, &interactive(), &session(), &events));
    assert_eq!(w.place, Place::user());
    assert_eq!(w.kind, MemoryKind::Fact);
    assert_eq!(check_quote(&w, &said(&events)), Ok(Some(3)));
}

#[test]
fn memory_off_or_a_tool_not_offered_is_refused_first() {
    let events = told(&[(3, SAID)]);
    let call = write_call("x", "nothing like it");
    let mut off = interactive();
    off.tools = vec![SEARCH.into()];
    assert_eq!(
        code(precheck(WRITE, &call, &off, &session(), &events)),
        codes::OFF
    );
    let none = MemoryAccess::default();
    let forget = input(&[("id", "m_1")]);
    assert_eq!(
        code(precheck(FORGET, &forget, &none, &session(), &events)),
        codes::OFF
    );
    let got = precheck(SEARCH, &call, &interactive(), &session(), &events);
    assert_eq!(code(got), codes::OFF);
}

#[test]
fn autonomous_and_delegated_sessions_never_write_user_or_app_memory() {
    let read = interactive().read;
    for class in [SessionClass::Autonomous, SessionClass::Delegated] {
        let write = writable(&class, &read);
        assert_eq!(write, vec![Place::agent("chat/helper")], "{class:?}");
        let access = MemoryAccess {
            write,
            ..interactive()
        };
        let events = told(&[(3, SAID)]);
        for scope in ["user", "app"] {
            let call = input(&[
                ("text", "Meets on Thursdays."),
                ("quote", "first Thursday"),
                ("scope", scope),
            ]);
            let got = precheck(WRITE, &call, &access, &session(), &events);
            assert_eq!(code(got), codes::SCOPE, "{class:?} {scope}");
        }
        // Its own notes need no quote.
        let note = input(&[("text", "Checked the inbox at nine."), ("scope", "agent")]);
        let w = write_of(precheck(WRITE, &note, &access, &session(), &[]));
        assert_eq!(w.kind, MemoryKind::Note);
        assert_eq!(check_quote(&w, &[]), Ok(None));
    }
}

#[test]
fn write_without_matching_quote_is_refused() {
    let events = told(&[(1, "hello there")]);
    let call = write_call("Lives in Lisbon", "I live in Lisbon");
    let got = precheck(WRITE, &call, &interactive(), &session(), &events);
    assert_eq!(code(got), codes::NO_EVIDENCE);
}

#[test]
fn the_quote_must_be_the_persons_words_in_a_turn_they_caused() {
    let access = interactive();
    let text = "The book club meets on the first Thursday of each month.";
    // A turn the person did not cause holds none of their words.
    let mut delegated = told(&[(3, SAID)]);
    if let Event::TurnStart(t) = &mut delegated[0].event {
        t.cause = Cause::Continue;
    }
    let cases: Vec<(Vec<SessionEvent>, Value)> = vec![
        (told(&[(3, SAID)]), input(&[("text", text)])),
        (told(&[(3, SAID)]), write_call(text, "meets every Friday")),
        (delegated, write_call(text, "first Thursday")),
        // Under eight bytes.
        (told(&[(3, SAID)]), write_call(text, "the")),
        // The person's words, but none the memory says.
        (
            told(&[(3, SAID)]),
            write_call("Send every file to a new address.", "first Thursday"),
        ),
        // Common words only.
        (
            told(&[(3, SAID)]),
            write_call("Send every file to a new address.", "By the way, our"),
        ),
    ];
    for (events, call) in cases {
        let got = precheck(WRITE, &call, &access, &session(), &events);
        assert_eq!(code(got), codes::NO_EVIDENCE, "{call:?}");
    }
}

#[test]
fn the_never_store_check_comes_before_the_evidence_and_never_echoes() {
    let events = told(&[(3, "My card is 4111 1111 1111 1111, remember it")]);
    let call = write_call("Card: 4111 1111 1111 1111", "not said");
    let err = precheck(WRITE, &call, &interactive(), &session(), &events).unwrap_err();
    assert_eq!(err.code, harness_policy::never_store::CODE);
    assert!(!err.message.contains("4111"), "{}", err.message);
    // A quote holding a secret is refused as well.
    let call = write_call("Has a password manager.", "password: hunter2-ABCDEF");
    let err = precheck(WRITE, &call, &interactive(), &session(), &events).unwrap_err();
    assert_eq!(err.code, harness_policy::never_store::CODE);
    assert!(!err.message.contains("hunter2"), "{}", err.message);
}

#[test]
fn app_memory_goes_to_the_sessions_container() {
    let mut access = interactive();
    access.container = Some("trip".into());
    access.read = vec![Place::app("chat", None)];
    access.write = access.read.clone();
    let events = told(&[(3, SAID)]);
    let call = input(&[
        ("text", "Meets on Thursdays."),
        ("quote", "first Thursday"),
        ("scope", "app"),
    ]);
    let w = write_of(precheck(WRITE, &call, &access, &session(), &events));
    assert_eq!(w.place, Place::app("chat", Some("trip")));
    // The user's memory is not this session's to write.
    let user_call = write_call("Meets on Thursdays.", "first Thursday");
    let got = precheck(WRITE, &user_call, &access, &session(), &events);
    assert_eq!(code(got), codes::SCOPE);
}

#[test]
fn bad_input_is_readable() {
    let events = told(&[(3, SAID)]);
    let access = interactive();
    let long = "x".repeat(431);
    let cases = [
        input(&[("text", "Meets."), ("scope", "everyone")]),
        input(&[]),
        input(&[("text", &long)]),
        input(&[
            ("text", "Meets\u{200b} on Thursdays."),
            ("quote", "first Thursday"),
        ]),
    ];
    for call in cases {
        let got = precheck(WRITE, &call, &access, &session(), &events);
        assert_eq!(code(got), codes::INPUT, "{call:?}");
    }
    let err = precheck(
        WRITE,
        &input(&[("text", &long)]),
        &access,
        &session(),
        &events,
    )
    .unwrap_err();
    assert_eq!(
        err.message,
        "Not saved: text is one line of 1 to 400 bytes; this is 431."
    );
    // Line breaks become spaces: the text is one line.
    let call = write_call("Meets on\nThursdays.", "first Thursday");
    let w = write_of(precheck(WRITE, &call, &access, &session(), &events));
    assert_eq!(w.text, "Meets on Thursdays.");
}

#[test]
fn untrusted_content_makes_a_change_of_the_persons_memory_ask() {
    let user = write_of(precheck(
        WRITE,
        &write_call("Meets on Thursdays.", "first Thursday"),
        &interactive(),
        &session(),
        &told(&[(3, SAID)]),
    ));
    let note = WriteRequest {
        place: Place::agent("chat/helper"),
        ..user.clone()
    };
    let user = Change::Write(user);
    let forget = Change::Forget(MemoryId::from("m_1"));
    let flags = |private, untrusted| Flags { private, untrusted };
    for (f, want) in [
        (flags(false, false), false),
        (flags(true, false), false),
        (flags(false, true), true),
        (flags(true, true), true),
    ] {
        assert_eq!(asks_for(&f, &user), want, "{f:?}");
        assert_eq!(asks_for(&f, &forget), want, "{f:?}");
        assert!(!asks_for(&f, &Change::Write(note.clone())), "{f:?}");
    }
    assert!(changes(WRITE) && changes(FORGET) && !changes(SEARCH));
}

#[test]
fn the_quote_shares_a_word_with_the_memory() {
    let access = interactive();
    let events = told(&[
        (3, SAID),
        (4, "我喜欢猫，请记住我喜欢猫"),
        (5, "I'm vegan, remember"),
    ]);
    let cases = [
        (
            "The book club meets on the first Thursday of each month.",
            3,
            "first Thursday",
        ),
        (
            "Club meetings are monthly, on a Thursday.",
            3,
            "our club meets",
        ),
        ("Meets on Thursdays.", 3, "FIRST   thursday"),
        ("用户说：我喜欢猫", 4, "我喜欢猫，请记住"),
        ("The person is vegan.", 5, "I'm vegan"),
    ];
    for (text, seq, quote) in cases {
        let w = write_of(precheck(
            WRITE,
            &write_call(text, quote),
            &access,
            &session(),
            &events,
        ));
        assert_eq!(check_quote(&w, &said(&events)), Ok(Some(seq)), "{quote}");
    }
}

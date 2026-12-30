// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Component actions through the host: a widget of the tier found and
//! shown, then the person acts on it. The action is a new user turn with
//! one `json` block, taken only with a token for that shown call, only
//! for an action its spec lists with values its schema accepts, and only
//! once: the component is frozen after.

use harness_core::*;
use harness_host::*;

const CARDS: &str =
    r#"{"cards":[{"title":"A"},{"title":"B"},{"title":"C"}],"fallback_text":"A, B or C."}"#;

struct Bed {
    m: MemoryHost,
    chat: Caller,
    s: SessionId,
    cards: CallId,
}

fn bed() -> Bed {
    bed_with(&[CARDS]).0
}

/// A session that found the cards and called them once per input, in one
/// step; with the calls, in order.
fn bed_with(shows: &[&str]) -> (Bed, Vec<CallId>) {
    let m = MemoryHost::new();
    let chat = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let (text, _) = harness_preset::builtin("chat").unwrap();
    let tools = "tools = [\"show_table\", \"show_steps\", \"show_metrics\", \"show_chart\"]\n";
    let tiered = text
        .replace("id = \"chat\"", "id = \"chat-tier\"")
        .replace(tools, &format!("{tools}found = [\"show_cards\"]\n"));
    assert!(tiered.contains("found = [\"show_cards\"]"));
    m.block_on(m.host.put_preset(&chat, tiered)).unwrap();
    let opts = CreateOptions::default();
    let s = m
        .block_on(
            m.host
                .create_session(&chat, &PresetId::from("chat-tier"), opts),
        )
        .unwrap();
    m.model
        .calls(&[("find_widget", r#"{"name":"show_cards"}"#)]);
    let calls: Vec<_> = shows.iter().map(|i| ("show_cards", *i)).collect();
    m.model.calls(&calls);
    m.model.text("Here are three.");
    m.model.text("Options");
    send(
        &m,
        &chat,
        &s,
        vec![Block::text("Some options, please.")],
        None,
    )
    .unwrap();
    let log = m.log(&s);
    let cards: Vec<_> = (log.iter())
        .filter_map(|e| match &e.event {
            Event::ToolCall(c) if c.tool == "show_cards" => Some(c.call.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(cards.len(), shows.len());
    let shown = log.iter().any(
        |e| matches!(&e.event, Event::ToolResult(r) if r.display == Some(DisplayOutcome::Shown)),
    );
    assert!(shown, "the cards were shown");
    let b = Bed {
        m,
        chat,
        s,
        cards: cards[0].clone(),
    };
    (b, cards)
}

fn send(
    m: &MemoryHost,
    c: &Caller,
    s: &SessionId,
    content: Vec<Block>,
    token: Option<UserActionToken>,
) -> Result<Accepted, HostError> {
    let input = Input {
        content,
        client_ref: None,
        user_action: token,
        screen: false,
    };
    m.block_on(m.host.send(c, s, input))
}

fn action(component: &str, call: &CallId, action: &str, values: &str) -> Block {
    let text = format!(
        r#"{{"component":"{component}","call":"{call}","action":"{action}","values":{values}}}"#
    );
    Block::Json {
        value: serde_json::from_str(&text).unwrap(),
    }
}

impl Bed {
    fn act(&self, block: Block, token: Option<UserActionToken>) -> Result<Accepted, HostError> {
        self.m.model.text("B it is.");
        let content = vec![Block::text("I pick B."), block];
        send(&self.m, &self.chat, &self.s, content, token)
    }

    fn token(&self) -> UserActionToken {
        self.m.component_action(&self.chat, &self.s, &self.cards)
    }
}

#[test]
fn an_action_with_its_token_is_a_new_turn_and_freezes_the_component() {
    let b = bed();
    let pick = action("show_cards", &b.cards, "pick", r#"{"index":1}"#);
    assert!(b.act(pick.clone(), Some(b.token())).is_ok());
    let log = b.m.log(&b.s);
    let user = log.iter().rev().find_map(|e| match &e.event {
        Event::User(u) => Some(u.content.clone()),
        _ => None,
    });
    assert!(user.unwrap().contains(&pick), "the turn holds the action");
    // Frozen: no token is good for it any more.
    assert_eq!(
        b.act(pick, Some(b.token())),
        Err(HostError::MissingUserAction)
    );
}

#[test]
fn an_action_needs_a_token_for_its_own_call() {
    let b = bed();
    let pick = action("show_cards", &b.cards, "pick", r#"{"index":0}"#);
    assert_eq!(b.act(pick.clone(), None), Err(HostError::MissingUserAction));
    let other =
        b.m.component_action(&b.chat, &b.s, &CallId::from("cal_0001"));
    assert_eq!(
        b.act(pick.clone(), Some(other)),
        Err(HostError::MissingUserAction)
    );
    let forged = UserActionToken(format!("ua-1-{}", b.cards));
    assert_eq!(
        b.act(pick.clone(), Some(forged)),
        Err(HostError::MissingUserAction)
    );
    // Still open after those refusals.
    assert!(b.act(pick, Some(b.token())).is_ok());
}

#[test]
fn only_an_action_the_spec_lists_with_values_it_accepts_is_taken() {
    let b = bed();
    let bad = [
        action("show_cards", &b.cards, "open", "{}"),
        action("show_cards", &b.cards, "pick", r#"{"index":3}"#),
        action("show_cards", &b.cards, "pick", r#"{"index":"1"}"#),
        action("show_table", &b.cards, "pick", r#"{"index":0}"#),
        action(
            "show_cards",
            &CallId::from("cal_9999"),
            "pick",
            r#"{"index":0}"#,
        ),
    ];
    for block in bad {
        let r = b.act(block.clone(), Some(b.token()));
        assert!(
            matches!(r, Err(HostError::InvalidInput(_))),
            "{block:?}: {r:?}"
        );
    }
    let mut odd = serde_json::from_str::<Value>(r#"{"action":"pick","extra":1}"#).unwrap();
    let r = b.act(Block::Json { value: odd.clone() }, Some(b.token()));
    assert!(matches!(r, Err(HostError::InvalidInput(_))), "{r:?}");
    odd = serde_json::from_str(r#"{"note":"not an action"}"#).unwrap();
    let two = vec![
        Block::text("Both."),
        action("show_cards", &b.cards, "pick", r#"{"index":0}"#),
        action("show_cards", &b.cards, "pick", r#"{"index":1}"#),
    ];
    let r = send(&b.m, &b.chat, &b.s, two, Some(b.token()));
    assert!(matches!(r, Err(HostError::InvalidInput(_))), "{r:?}");
    // A json block that is not an action needs no token.
    b.m.model.text("Noted.");
    let plain = vec![Block::text("A note."), Block::Json { value: odd }];
    assert!(send(&b.m, &b.chat, &b.s, plain, None).is_ok());
}

#[test]
fn a_component_takes_one_action_even_while_its_turn_runs() {
    let m = MemoryHost::new();
    let chat = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let (text, _) = harness_preset::builtin("chat").unwrap();
    let tools = "tools = [\"show_table\", \"show_steps\", \"show_metrics\", \"show_chart\"]\n";
    let tiered = text
        .replace("id = \"chat\"", "id = \"chat-tier\"")
        .replace(tools, &format!("{tools}found = [\"show_cards\"]\n"));
    m.block_on(m.host.put_preset(&chat, tiered)).unwrap();
    let opts = CreateOptions::default();
    let s = m
        .block_on(
            m.host
                .create_session(&chat, &PresetId::from("chat-tier"), opts),
        )
        .unwrap();
    m.model
        .calls(&[("find_widget", r#"{"name":"show_cards"}"#)]);
    m.model.calls(&[("show_cards", CARDS)]);
    // The turn goes on after the cards are shown.
    m.model
        .hang(vec![Ok(harness_log::ModelEvent::Text("Thinking".into()))]);
    send(&m, &chat, &s, vec![Block::text("Options.")], None).unwrap();
    let cards = m.log(&s).iter().find_map(|e| match &e.event {
        Event::ToolCall(c) if c.tool == "show_cards" => Some(c.call.clone()),
        _ => None,
    });
    let cards = cards.unwrap();
    let pick = |i: u32| {
        let values = format!(r#"{{"index":{i}}}"#);
        vec![
            Block::text("This one."),
            action("show_cards", &cards, "pick", &values),
        ]
    };
    let first = m.component_action(&chat, &s, &cards);
    assert!(send(&m, &chat, &s, pick(0), Some(first)).is_ok());
    let second = m.component_action(&chat, &s, &cards);
    assert_eq!(
        send(&m, &chat, &s, pick(2), Some(second)),
        Err(HostError::MissingUserAction)
    );
}

#[test]
fn of_two_actions_sent_at_once_one_is_taken() {
    let b = bed();
    let pick = |i: u32| {
        let values = format!(r#"{{"index":{i}}}"#);
        Input {
            content: vec![
                Block::text("This one."),
                action("show_cards", &b.cards, "pick", &values),
            ],
            client_ref: None,
            user_action: Some(b.token()),
            screen: false,
        }
    };
    b.m.model.text("Noted.");
    b.m.model.text("Noted.");
    let mut one = b.m.host.send(&b.chat, &b.s, pick(0));
    let mut two = b.m.host.send(&b.chat, &b.s, pick(2));
    let (mut r1, mut r2) = (None, None);
    let both = std::future::poll_fn(|cx| {
        use std::task::Poll;
        if r1.is_none() {
            if let Poll::Ready(r) = one.as_mut().poll(cx) {
                r1 = Some(r.map(|_| ()));
            }
        }
        if r2.is_none() {
            if let Poll::Ready(r) = two.as_mut().poll(cx) {
                r2 = Some(r.map(|_| ()));
            }
        }
        match (&r1, &r2) {
            (Some(_), Some(_)) => Poll::Ready(()),
            _ => Poll::Pending,
        }
    });
    b.m.block_on(both);
    let mut got = vec![r1.unwrap(), r2.unwrap()];
    got.sort_by_key(|r| r.is_err());
    assert_eq!(got, vec![Ok(()), Err(HostError::MissingUserAction)]);
    let acts = (b.m.log(&b.s).iter())
        .filter(|e| matches!(&e.event, Event::User(u) if u.content.iter().any(|c| matches!(c, Block::Json { .. }))))
        .count();
    assert_eq!(acts, 1, "one action is in the log");
}

#[test]
fn a_component_drawn_as_text_or_not_drawn_takes_no_action() {
    // Three shows a turn: the fourth is drawn as its text, the fifth,
    // with no text, is not drawn at all.
    let bare = r#"{"cards":[{"title":"A"},{"title":"B"}]}"#;
    let (b, calls) = bed_with(&[CARDS, CARDS, CARDS, CARDS, bare]);
    let outcome = |call: &CallId| {
        b.m.log(&b.s).iter().find_map(|e| match &e.event {
            Event::ToolResult(r) if &r.call == call => Some(r.display.clone()),
            _ => None,
        })
    };
    assert_eq!(outcome(&calls[3]), Some(Some(DisplayOutcome::Fallback)));
    assert_eq!(outcome(&calls[4]), Some(None));
    for call in &calls[3..] {
        let t = b.m.component_action(&b.chat, &b.s, call);
        let pick = action("show_cards", call, "pick", r#"{"index":0}"#);
        assert_eq!(b.act(pick, Some(t)), Err(HostError::MissingUserAction));
    }
    // A shown one still takes its action.
    let pick = action("show_cards", &calls[0], "pick", r#"{"index":0}"#);
    let t = b.m.component_action(&b.chat, &b.s, &calls[0]);
    assert!(b.act(pick, Some(t)).is_ok());
}

#[test]
fn an_action_the_session_refuses_leaves_the_component_open() {
    let b = bed();
    b.m.inject_panic(&b.s);
    let _ = send(&b.m, &b.chat, &b.s, vec![Block::text("Boom")], None);
    b.m.run();
    let pick = action("show_cards", &b.cards, "pick", r#"{"index":1}"#);
    assert_eq!(
        b.act(pick.clone(), Some(b.token())),
        Err(HostError::SessionFailed)
    );
    // Not frozen by the refused one: the log shows no action, and a new
    // token is still good for it.
    let t = b.token();
    let target = user_actions::Target::Action(b.cards.clone());
    assert!(b.m.scopes.verify_action(&b.chat, &t, &b.s, &target));
    assert_eq!(b.act(pick, Some(b.token())), Err(HostError::SessionFailed));
}

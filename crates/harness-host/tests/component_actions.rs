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
    m.model.calls(&[("show_cards", CARDS)]);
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
    let cards = log.iter().find_map(|e| match &e.event {
        Event::ToolCall(c) if c.tool == "show_cards" => Some(c.call.clone()),
        _ => None,
    });
    let shown = log.iter().any(
        |e| matches!(&e.event, Event::ToolResult(r) if r.display == Some(DisplayOutcome::Shown)),
    );
    assert!(shown, "the cards were shown");
    Bed {
        m,
        chat,
        s,
        cards: cards.unwrap(),
    }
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

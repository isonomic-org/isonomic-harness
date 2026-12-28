// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The search cases of the store suite (rules MEM-16 and MEM-19). Each
//! writes sessions through `put_meta` and `append` only, so it runs on
//! any store, and an index cannot hold what must not be found.

use super::{Bench, SessionMeta};
use harness_core::contract::wait;
use harness_core::search::{SessionHits, SessionQuery, Speaker};
use harness_core::*;

/// The search cases, in run order.
pub(super) fn cases<B: Bench>() -> [super::Case<B>; 14] {
    [
        ("search_never_returns_another_owners_event", owners),
        ("search_needs_every_word_in_one_event", every_word),
        ("whole_words_and_unspaced_scripts", whole_words),
        ("marks_and_case_are_folded", folded),
        ("tool_result_text_is_never_found", never_tools),
        ("delegated_sessions_are_never_found", delegated),
        ("one_hit_per_session_newest_first", newest_first),
        ("forks_of_one_parent_count_once", forks),
        ("within_lists_every_match_in_order_before", within),
        ("skip_leaves_the_caller_out", skip),
        ("recent_lists_without_words", recent),
        ("untrusted_mark_follows_the_log", untrusted),
        ("purged_session_is_gone_at_once", purged),
        ("bad_cursor_is_refused", bad_cursor),
    ]
}

/// A session being written: its row and its events.
struct Log {
    meta: SessionMeta,
    events: Vec<SessionEvent>,
}

impl Log {
    fn new(id: &str, app: &str, updated_at: Millis) -> Self {
        let mut meta = super::row(&SessionId::from(id), app, None);
        meta.updated_at = updated_at;
        Self {
            meta,
            events: Vec::new(),
        }
    }

    fn push(&mut self, turn: u32, step: Option<u32>, event: Event) -> &mut Self {
        let seq = self.events.len() as Seq + 1;
        self.events.push(SessionEvent {
            session: self.meta.id.clone(),
            seq,
            at: 1_000 + seq,
            turn: Some(TurnId::from(format!("trn_{turn}").as_str())),
            step: step.map(|s| StepId::from(format!("stp_{turn}_{s}").as_str())),
            event,
        });
        self
    }

    /// A turn the person started: their message, then a reply.
    fn turn(&mut self, says: &str, reply: &str) -> &mut Self {
        let n = self.events.len() as u32 + 1;
        let start = Event::TurnStart(TurnStart {
            cause: Cause::User,
            wake: None,
            capture: None,
            fresh: false,
        });
        let user = Event::User(User {
            content: vec![Block::text(says)],
        });
        self.push(n, None, start).push(n, None, user);
        self.push(n, Some(1), step(Purpose::Reply, None));
        self.push(n, Some(1), assistant(reply))
    }

    /// A turn with a tool call and its result `text`, from a tool of
    /// these `effects`.
    fn tool_turn(&mut self, text: &str, effects: Vec<Effect>) -> &mut Self {
        let n = self.events.len() as u32 + 1;
        let spec = ToolSpec {
            name: "fetch_page".into(),
            description: "Read a page.".into(),
            input_schema: Value::object([("type", Value::from("object"))]),
            kind: ToolKind::Engine,
            effects: effects.clone(),
            concurrency: Concurrency::Serial,
            scope: None,
        };
        let call = ToolCall {
            call: CallId::from(format!("cal_{n}").as_str()),
            tool: "fetch_page".into(),
            kind: ToolKind::Engine,
            input: Value::object([("url", Value::from("https://example.org"))]),
            input_raw: None,
            effects,
            batch: None,
            child: None,
        };
        let result = ToolResult {
            meta: None,
            call: call.call.clone(),
            outcome: ToolOutcome::Ok,
            content: vec![Block::text(text)],
            error: None,
            truncated: None,
            duration_ms: None,
            display: None,
        };
        self.push(n, Some(1), step(Purpose::Reply, Some(vec![spec])));
        self.push(n, Some(1), Event::ToolCall(call));
        self.push(n, Some(1), Event::ToolResult(result))
    }

    fn put<B: Bench>(&self, store: &B) {
        wait(store.put_meta(&self.meta)).expect("the row is kept");
        wait(store.append(&self.meta.id, &self.events)).expect("the events are kept");
    }
}

fn step(purpose: Purpose, tools: Option<Vec<ToolSpec>>) -> Event {
    Event::StepStart(StepStart {
        purpose,
        model: "local:small".into(),
        params: Params {
            max_output_tokens: 1_024,
            reasoning: Reasoning::Off,
            options: Default::default(),
        },
        tools,
        memory_policy: None,
        vision: false,
    })
}

fn assistant(text: &str) -> Event {
    Event::Assistant(Assistant {
        content: vec![
            Block::Reasoning {
                text: format!("thinking about {text}"),
                elapsed_ms: None,
            },
            Block::text(text),
        ],
        stop: StopReason::End,
        stream: Vec::new(),
        usage: None,
        continues: None,
    })
}

fn query(owner: Option<&str>, words: &[&str]) -> SessionQuery {
    SessionQuery {
        owner: owner.map(AppId::from),
        words: words.iter().map(|w| (*w).to_owned()).collect(),
        ..SessionQuery::default()
    }
}

fn search<B: Bench>(store: &B, q: &SessionQuery) -> SessionHits {
    wait(store.search(q)).expect("the store searches")
}

fn ids(hits: &SessionHits) -> Vec<&str> {
    hits.hits.iter().map(|h| h.session.as_str()).collect()
}

fn owners<B: Bench>(store: &B) {
    Log::new("ses_a1", "a1", 2_000)
        .turn("the migration plan", "ok")
        .put(store);
    Log::new("ses_a2", "a2", 3_000)
        .turn("migration notes", "ok")
        .put(store);
    let found = search(store, &query(Some("a1"), &["migration"]));
    assert_eq!(ids(&found), ["ses_a1"]);
    assert_eq!(found.hits[0].app, AppId::from("a1"));
    // No owner (the shell) reads every app.
    let all = search(store, &query(None, &["migration"]));
    assert_eq!(ids(&all), ["ses_a2", "ses_a1"]);
    assert!(search(store, &query(Some("a3"), &["migration"]))
        .hits
        .is_empty());
}

fn every_word<B: Bench>(store: &B) {
    Log::new("ses_1", "a1", 2_000)
        .turn("the kestrel", "a falcon")
        .put(store);
    assert!(search(store, &query(Some("a1"), &["kestrel", "falcon"]))
        .hits
        .is_empty());
    assert_eq!(
        search(store, &query(Some("a1"), &["the", "kestrel"]))
            .hits
            .len(),
        1
    );
}

fn whole_words<B: Bench>(store: &B) {
    Log::new("ses_1", "a1", 2_000)
        .turn("the braid uses AI", "今日は東京で会議")
        .put(store);
    assert_eq!(search(store, &query(Some("a1"), &["ai"])).hits.len(), 1);
    assert!(search(store, &query(Some("a1"), &["brai"])).hits.is_empty());
    let found = search(store, &query(Some("a1"), &["東京"]));
    assert_eq!(found.hits[0].speaker, Speaker::Assistant);
}

fn folded<B: Bench>(store: &B) {
    Log::new("ses_1", "a1", 2_000)
        .turn("Un CAFÉ", "ok")
        .put(store);
    Log::new("ses_2", "a1", 1_500)
        .turn("a Cafe", "ok")
        .put(store);
    let found = search(store, &query(Some("a1"), &["cafe"]));
    assert_eq!(ids(&found), ["ses_1", "ses_2"]);
}

fn never_tools<B: Bench>(store: &B) {
    let mut log = Log::new("ses_1", "a1", 2_000);
    log.turn("read it", "done")
        .tool_turn("zanzibar", vec![Effect::ReadsPrivateData]);
    let context = Event::System(System {
        untrusted: false,
        origin: SystemOrigin::Context,
        text: "zanzibar".into(),
        context: None,
        memory: Vec::new(),
        memory_policy: None,
        memory_layout: None,
    });
    log.push(9, None, context);
    log.push(9, Some(2), step(Purpose::Summary, None));
    log.push(9, Some(2), assistant("zanzibar summary"));
    let skill = Block::Skill(harness_core::block::SkillBlock {
        name: "zanzibar".into(),
        root: "bundled".into(),
        hash: String::new(),
        part: 1,
        parts: 1,
        text: "zanzibar".into(),
    });
    log.push(
        9,
        None,
        Event::User(User {
            content: vec![skill],
        }),
    );
    log.put(store);
    assert!(search(store, &query(Some("a1"), &["zanzibar"]))
        .hits
        .is_empty());
    // Reasoning is never searched either.
    assert!(search(store, &query(Some("a1"), &["thinking"]))
        .hits
        .is_empty());
}

fn delegated<B: Bench>(store: &B) {
    let mut log = Log::new("ses_1", "a1", 2_000);
    log.meta.class = SessionClass::Delegated;
    log.turn("kestrel", "ok").put(store);
    assert!(search(store, &query(Some("a1"), &["kestrel"]))
        .hits
        .is_empty());
}

fn newest_first<B: Bench>(store: &B) {
    let mut log = Log::new("ses_1", "a1", 2_000);
    log.turn("kestrel", "ok")
        .turn("kestrel kestrel", "ok")
        .put(store);
    Log::new("ses_2", "a1", 3_000)
        .turn("kestrel", "ok")
        .put(store);
    let found = search(store, &query(Some("a1"), &["kestrel"]));
    assert_eq!(ids(&found), ["ses_2", "ses_1"]);
    // The event with the most occurrences.
    assert_eq!(found.hits[1].passage, "kestrel kestrel");
    assert_eq!(found.hits[1].speaker, Speaker::You);
}

fn forks<B: Bench>(store: &B) {
    let said = "we chose the Friday migration";
    Log::new("ses_p", "a1", 1_000).turn(said, "ok").put(store);
    for (n, at) in [(1, 2_000), (2, 3_000), (3, 4_000)] {
        let mut fork = Log::new(&format!("ses_f{n}"), "a1", at);
        fork.meta.forked_from = Some((SessionId::from("ses_p"), 2));
        fork.turn(said, "ok").put(store);
    }
    for n in 1..=4 {
        let other = format!("the friday migration, take {n}");
        Log::new(&format!("ses_o{n}"), "a1", 500 + n)
            .turn(&other, "ok")
            .put(store);
    }
    let mut q = query(Some("a1"), &["friday", "migration"]);
    q.limit = 5;
    let found = search(store, &q);
    assert_eq!(
        ids(&found),
        ["ses_f3", "ses_o4", "ses_o3", "ses_o2", "ses_o1"]
    );
    let repeated = found.hits.iter().filter(|h| h.passage == said).count();
    assert_eq!(repeated, 1);
}

fn within<B: Bench>(store: &B) {
    let mut log = Log::new("ses_1", "a1", 2_000);
    log.turn("kestrel one", "kestrel two")
        .turn("kestrel three", "none");
    log.put(store);
    let mut q = query(Some("a1"), &["kestrel"]);
    q.within = Some(SessionId::from("ses_1"));
    let all = search(store, &q);
    let seqs: Vec<Seq> = all.hits.iter().map(|h| h.seq).collect();
    assert_eq!(seqs, [2, 4, 6]);
    q.before = Some(6);
    q.limit = 1;
    let page = search(store, &q);
    assert_eq!((page.hits.len(), page.next.as_deref()), (1, Some("2")));
    q.cursor = page.next;
    let next = search(store, &q);
    assert_eq!(next.hits[0].seq, 4);
    assert_eq!(next.next, None);
}

fn skip<B: Bench>(store: &B) {
    Log::new("ses_1", "a1", 2_000)
        .turn("kestrel", "ok")
        .put(store);
    let mut q = query(Some("a1"), &["kestrel"]);
    q.skip = Some(SessionId::from("ses_1"));
    assert!(search(store, &q).hits.is_empty());
}

fn recent<B: Bench>(store: &B) {
    Log::new("ses_1", "a1", 2_000).turn("one", "ok").put(store);
    Log::new("ses_2", "a1", 3_000).turn("two", "ok").put(store);
    let found = search(store, &query(Some("a1"), &[]));
    assert_eq!(ids(&found), ["ses_2", "ses_1"]);
    assert!(found
        .hits
        .iter()
        .all(|h| h.seq == 0 && h.passage.is_empty()));
}

fn untrusted<B: Bench>(store: &B) {
    let mut web = Log::new("ses_1", "a1", 2_000);
    web.tool_turn("a page", vec![Effect::IngestsUntrustedContent]);
    web.turn("budget", "ok").put(store);
    Log::new("ses_2", "a1", 1_000)
        .turn("budget", "ok")
        .put(store);
    let found = search(store, &query(Some("a1"), &["budget"]));
    let marks: Vec<bool> = found.hits.iter().map(|h| h.untrusted).collect();
    assert_eq!(marks, [true, false]);
}

fn purged<B: Bench>(store: &B) {
    Log::new("ses_1", "a1", 2_000)
        .turn("kestrel", "ok")
        .put(store);
    wait(store.purge(&[SessionId::from("ses_1")])).expect("the purge");
    assert!(search(store, &query(Some("a1"), &["kestrel"]))
        .hits
        .is_empty());
}

fn bad_cursor<B: Bench>(store: &B) {
    Log::new("ses_1", "a1", 2_000)
        .turn("kestrel", "ok")
        .put(store);
    let mut q = query(Some("a1"), &["kestrel"]);
    q.cursor = Some("not a cursor".into());
    assert!(wait(store.search(&q)).is_err());
}

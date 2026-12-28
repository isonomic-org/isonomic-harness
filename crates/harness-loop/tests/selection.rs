// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The rules the harness uses to pick a UI component for a turn
//! (`docs/components.md`), in the chat preset: which display and ask tools
//! a session offers when the app sends a component set or none, where the
//! app's catalog goes in the system text and when it is left out, and the
//! per-turn limits: at most three components shown and two asks put to the
//! person, with retries, refusals, `ask_user` and words-only turns using no
//! slot, and the count starting again in each new turn.

mod common;
use common::*;
use harness_core::ask::{ask_tool_spec, ASK_SPECS};
use harness_core::components::{Components, ASKS_PER_TURN, SHOWN_AS_TEXT_LIMIT, SHOWS_PER_TURN};
use harness_core::*;
use harness_loop::*;

const TABLE: &str = r#"{"columns": [{"title": "City"}, {"title": "Rain", "numeric": true}], "rows": [["Lisbon", "774"], ["Porto", "1,254"]], "fallback_text": "Lisbon 774, Porto 1,254."}"#;
const BAD_TABLE: &str = r#"{"columns": [{"title": "City"}, {"title": "Rain", "numeric": true}], "rows": [["Lisbon", "774"], ["Porto"]], "fallback_text": "Lisbon 774, Porto 1,254."}"#;
const CHART: &str = r#"{"kind": "bar", "points": [{"label": "a", "value": 1}, {"label": "b", "value": 2}], "fallback_text": "a 1, b 2."}"#;
const FORM: &str = r#"{"title": "Book the table", "fields": [{"name": "name", "label": "Name", "kind": "text"}, {"name": "seating", "label": "Seating", "kind": "select", "options": ["Inside", "Terrace"]}]}"#;
const NO_TITLE: &str = r#"{"fields": [{"name": "name", "label": "Name", "kind": "text"}]}"#;
const DECISIONS: &str = r#"{"decisions": [{"id": "send", "title": "Send it today?", "primary": "Send", "secondary": "Wait"}]}"#;
const PROMPT: &str = r#"{"prompt": "Which day?"}"#;
const ANSWER: &str = r#"{"answered":true,"values":{"name":"Ana","seating":"Terrace"}}"#;
const CATALOG: &str = "Use show_table to compare, ask_form to book.";

const SHOWS: [&str; 4] = ["show_table", "show_steps", "show_metrics", "show_chart"];
const ASKS: [&str; 4] = ["ask_form", "ask_decisions", "ask_time_slot", "ask_period"];

/// What an app registers: `ask_user`, then every ask spec.
fn registered() -> Vec<ToolSpec> {
    let mut tools = vec![spec("ask_user", ToolKind::Engine, &[], Concurrency::Serial)];
    tools.extend(ASK_SPECS.iter().map(ask_tool_spec));
    tools
}

fn set(show: &[&str], ask: &[&str], catalog: Option<&str>) -> Components {
    Components {
        show: show.iter().map(|s| (*s).to_owned()).collect(),
        ask: ask.iter().map(|s| (*s).to_owned()).collect(),
        catalog: catalog.map(str::to_owned),
        batch: false,
    }
}

/// A session whose `session.start` carries `components`.
fn session(mut cfg: Config, profile: Profile, components: Option<Components>) -> Driver {
    cfg.profile = Some(profile.clone());
    cfg.offer_asks();
    cfg.offer_display();
    let start = SessionStart {
        depth: 0,
        flags: None,
        memory_off: false,
        outside_frame: false,
        policy: None,
        class: SessionClass::Interactive,
        app: AppId::from("chat"),
        principal: Principal {
            kind: PrincipalKind::User,
            id: None,
        },
        preset: cfg.preset.reference.clone(),
        parent: None,
        profile: Some(profile),
        model: None,
        limits: None,
        components,
    };
    let (s, outs) = Session::create(cfg, SessionId::from("ses_0001"), start, T0);
    Driver {
        s,
        now: T0,
        requests: Vec::new(),
        runs: Vec::new(),
        outs,
    }
}

fn chat(components: Option<Components>) -> Driver {
    let cfg = Config::new(preset("chat"), None, registered());
    session(cfg, Profile::Standard, components)
}

fn shown(tools: &[ToolSpec]) -> Vec<String> {
    let f = |t: &&ToolSpec| t.kind == ToolKind::Display;
    tools.iter().filter(f).map(|t| t.name.clone()).collect()
}

fn asked(tools: &[ToolSpec]) -> Vec<String> {
    let f = |t: &&ToolSpec| t.kind == ToolKind::Client && ask::ask_spec(&t.name).is_some();
    tools.iter().filter(f).map(|t| t.name.clone()).collect()
}

fn preset_texts(d: &Driver) -> Vec<String> {
    d.own()
        .iter()
        .filter_map(|e| match &e.event {
            Event::System(s) if s.origin == SystemOrigin::Preset => Some(s.text.clone()),
            _ => None,
        })
        .collect()
}

fn text_of(r: &ToolResult) -> String {
    r.content
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// What became of one call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Got {
    /// Drawn as the component.
    Shown,
    /// Sent back for one retry.
    Retry,
    /// Invalid a second time: shown as its text.
    Fallback,
    /// Over the turn's shows: `display.limit`, shown as its text.
    DisplayLimit,
    /// Reached the app (or the host) and was answered.
    App,
    /// An ask refused as invalid before the app saw it.
    AskInvalid,
    /// Over the turn's asks: `ask.limit`, not run.
    AskLimit,
    /// Not a tool this session offers.
    Unknown,
}
use Got::*;

fn got(r: &ToolResult) -> Got {
    let code = r.error.as_ref().map(|e| e.code.as_str());
    let got = match (&r.display, code) {
        (Some(DisplayOutcome::Shown), None) => Shown,
        (Some(DisplayOutcome::Retry), Some("display.invalid")) => Retry,
        (Some(DisplayOutcome::Fallback), None) => Fallback,
        (Some(DisplayOutcome::Fallback), Some(DISPLAY_LIMIT)) => DisplayLimit,
        (None, _) if r.duration_ms.is_some() => App,
        (None, Some(ASK_INVALID)) => AskInvalid,
        (None, Some(ASK_LIMIT)) => AskLimit,
        (None, Some("tool.unknown")) => Unknown,
        other => panic!("unexpected result {other:?}"),
    };
    match got {
        DisplayLimit => assert_eq!(text_of(r), SHOWN_AS_TEXT_LIMIT),
        AskLimit => assert_eq!(text_of(r), "Ask in words instead."),
        _ => {}
    }
    got
}

/// One turn: the model's steps of calls, then a reply in words.
struct Turn {
    steps: &'static [&'static [(&'static str, &'static str)]],
    want: &'static [Got],
}

/// A turn in which the model calls no component.
const WORDS: Turn = Turn {
    steps: &[],
    want: &[],
};

struct Case {
    name: &'static str,
    /// The component set (show, ask) the app sends; `None` for none.
    set: Option<(&'static [&'static str], &'static [&'static str])>,
    turns: &'static [Turn],
}

/// Run each case in a session of its own: each call's result, in the
/// model's order, is the one wanted, only answered calls ran, and each
/// turn ends on its reply.
fn run(cases: &[Case]) {
    for case in cases {
        let components = case.set.map(|(s, a)| set(s, a, None));
        let mut d = chat(components);
        for (n, turn) in case.turns.iter().enumerate() {
            let runs = d.runs.len();
            let ends = d.types().iter().filter(|t| *t == "turn.end").count();
            let from = d.s.events().len();
            d.user("Go on.");
            let mut answered = runs;
            for step in turn.steps {
                d.call_tools(step);
                // Asks open one at a time: answer each as it opens.
                while answered < d.runs.len() {
                    let call = d.runs[answered].0.call.clone();
                    d.tool_ok(&call, ANSWER);
                    answered += 1;
                }
            }
            let events = &d.s.events()[from..];
            let result = |c: &CallId| {
                events.iter().find_map(|e| match &e.event {
                    Event::ToolResult(r) if &r.call == c => Some(got(r)),
                    _ => None,
                })
            };
            let gots: Vec<Got> = events
                .iter()
                .filter_map(|e| match &e.event {
                    Event::ToolCall(c) => result(&c.call),
                    _ => None,
                })
                .collect();
            assert_eq!(gots, turn.want, "{}: turn {n}", case.name);
            let ran = turn.want.iter().filter(|g| **g == App).count();
            assert_eq!(d.runs.len() - runs, ran, "{}: turn {n} runs", case.name);
            d.reply("Here it is.");
            if n == 0 {
                d.reply("Title");
            }
            let now = d.types().iter().filter(|t| *t == "turn.end").count();
            assert!(now > ends, "{}: turn {n} ended", case.name);
        }
        d.check();
    }
}

#[test]
fn the_offer_is_the_presets_tools_the_app_also_has_in_the_presets_order() {
    let mut all = chat(None);
    all.user("Hi.");
    assert_eq!(shown(&all.last_request().tools), SHOWS);
    assert_eq!(asked(&all.last_request().tools), ASKS);

    // Names in the app's order, one the preset does not list.
    let some = set(
        &["show_chart", "show_table"],
        &["ask_period", "ask_amount", "ask_form"],
        None,
    );
    let mut d = chat(Some(some.clone()));
    d.user("Hi.");
    let tools = d.last_request().tools.clone();
    assert_eq!(shown(&tools), ["show_table", "show_chart"]);
    assert_eq!(asked(&tools), ["ask_form", "ask_period"]);
    assert_eq!(tools[0].name, "ask_user", "ask_user is not a component");
    let start = d.own().iter().find_map(|e| match &e.event {
        Event::SessionStart(s) => Some(s.components.clone()),
        _ => None,
    });
    assert_eq!(start, Some(Some(some.clone())), "the start records the set");
    d.reply("Hello.");
    d.reply("Greeting");

    // Registered again, the set still holds.
    d.send(Input::Tools(registered()));
    d.user("Again.");
    assert_eq!(shown(&d.last_request().tools), ["show_table", "show_chart"]);
    assert_eq!(asked(&d.last_request().tools), ["ask_form", "ask_period"]);
    d.reply("Hello again.");
    d.check();

    // An empty set offers none; ask_user stays.
    let mut none = chat(Some(Components::default()));
    none.user("Hi.");
    let tools = &none.last_request().tools;
    assert!(shown(tools).is_empty() && asked(tools).is_empty());
    assert_eq!(tools.len(), 1);
    none.reply("Hello.");
    none.check();

    // A change of model keeps the set, and gives it back after a model
    // that is offered none.
    let cfg = Config::new(preset("chat"), Some(Profile::Standard), registered())
        .with_components(Some(some));
    let small = cfg.clone().with_model(Some(display::SMALLEST_MODEL));
    assert!(shown(&small.tools).is_empty() && asked(&small.tools).is_empty());
    for c in [
        cfg.with_model(Some("local:other")),
        small.with_model(Some("local:default")),
    ] {
        assert_eq!(shown(&c.tools), ["show_table", "show_chart"]);
        assert_eq!(asked(&c.tools), ["ask_form", "ask_period"]);
    }
}

#[test]
fn a_resumed_session_offers_the_set_its_start_recorded() {
    let mut d = chat(Some(set(&["show_steps"], &["ask_decisions"], None)));
    d.user("Hi.");
    d.reply("Hello.");
    d.reply("Greeting");
    let cfg = Config::new(preset("chat"), Some(Profile::Standard), registered());
    let events = d.s.events().to_vec();
    let (s, outs) = Session::resume(cfg, SessionId::from("ses_0001"), events, d.now);
    let mut r = Driver {
        s,
        now: d.now,
        requests: Vec::new(),
        runs: Vec::new(),
        outs,
    };
    r.user("Again.");
    assert_eq!(shown(&r.last_request().tools), ["show_steps"]);
    assert_eq!(asked(&r.last_request().tools), ["ask_decisions"]);
    r.reply("Hello again.");
    r.check();
}

#[test]
fn the_catalog_follows_the_preset_prompt_while_a_component_is_offered() {
    let chat_prompt = preset("chat").system_prompt_for(true);
    let with = format!("{chat_prompt}\n\n{CATALOG}");

    let mut d = chat(Some(set(&["show_table"], &["ask_form"], Some(CATALOG))));
    assert_eq!(preset_texts(&d), [with.as_str()]);
    d.user("Hi.");
    assert!(d.last_request().system.contains(&with));
    d.reply("Hello.");
    d.reply("Greeting");
    d.check();

    // Before the skill catalog.
    let mut cfg = Config::new(preset("chat"), None, registered());
    cfg.skills = Some("Skills: none yet.".into());
    let set_ = set(&[], &["ask_form"], Some(CATALOG));
    let d = session(cfg, Profile::Standard, Some(set_));
    assert_eq!(preset_texts(&d), [format!("{with}\n\nSkills: none yet.")]);

    // An ask-only set whose asks go: the catalog goes with them.
    let only_asks = set(&[], &["ask_form"], Some(CATALOG));
    let mut d = chat(Some(only_asks));
    d.send(Input::Tools(vec![spec(
        "ask_user",
        ToolKind::Engine,
        &[],
        Concurrency::Serial,
    )]));
    assert_eq!(preset_texts(&d), [with, chat_prompt.clone()]);
    d.user("Hi.");
    assert!(!d.last_request().system.contains(CATALOG));
    d.reply("Hello.");
    d.check();

    // Left out: a set that offers none, the low profile, no catalog.
    let low = session(
        Config::new(preset("chat"), None, registered()),
        Profile::Low,
        Some(set(&["show_table"], &["ask_form"], Some(CATALOG))),
    );
    let cases = [
        chat(Some(set(&[], &[], Some(CATALOG)))),
        low,
        chat(Some(set(&["show_table"], &["ask_form"], None))),
        chat(None),
    ];
    for d in &cases {
        let texts = preset_texts(d);
        assert_eq!(texts.len(), 1);
        assert!(!texts[0].contains(CATALOG), "{}", texts[0]);
        assert!(texts[0].starts_with("You are Isonomic"));
    }
    assert_eq!(preset_texts(&cases[0])[0], chat_prompt);
}

#[test]
fn a_turn_shows_at_most_three_components() {
    assert_eq!(SHOWS_PER_TURN, 3);
    const T: (&str, &str) = ("show_table", TABLE);
    const BAD: (&str, &str) = ("show_table", BAD_TABLE);
    const C: (&str, &str) = ("show_chart", CHART);
    run(&[
        Case {
            name: "three shown, a fourth limited",
            set: None,
            turns: &[Turn {
                steps: &[&[T, C, T, C]],
                want: &[Shown, Shown, Shown, DisplayLimit],
            }],
        },
        Case {
            name: "the fourth is limited before its input is read",
            set: None,
            turns: &[Turn {
                steps: &[&[T, T, T, BAD]],
                want: &[Shown, Shown, Shown, DisplayLimit],
            }],
        },
        Case {
            name: "a retry uses no slot",
            set: None,
            turns: &[Turn {
                steps: &[&[BAD], &[T, T, T, C]],
                want: &[Retry, Shown, Shown, Shown, DisplayLimit],
            }],
        },
        Case {
            name: "a fallback uses a slot",
            set: None,
            turns: &[Turn {
                steps: &[&[BAD], &[BAD, T, C, C]],
                want: &[Retry, Fallback, Shown, Shown, DisplayLimit],
            }],
        },
        Case {
            name: "the count runs across steps",
            set: None,
            turns: &[Turn {
                steps: &[&[T], &[C, T], &[C], &[T]],
                want: &[Shown, Shown, Shown, DisplayLimit, DisplayLimit],
            }],
        },
        Case {
            name: "the count starts again in a new turn",
            set: None,
            turns: &[
                Turn {
                    steps: &[&[T, T, T, T]],
                    want: &[Shown, Shown, Shown, DisplayLimit],
                },
                Turn {
                    steps: &[&[C, C, C, C]],
                    want: &[Shown, Shown, Shown, DisplayLimit],
                },
                WORDS,
                Turn {
                    steps: &[&[BAD, T]],
                    want: &[Retry, Shown],
                },
            ],
        },
        Case {
            name: "with a set, its components only",
            set: Some((&["show_table"], &[])),
            turns: &[Turn {
                steps: &[&[C, T, T, T, T]],
                want: &[Unknown, Shown, Shown, Shown, DisplayLimit],
            }],
        },
        Case {
            name: "words only",
            set: None,
            turns: &[WORDS, WORDS],
        },
        Case {
            name: "words only, with an empty set",
            set: Some((&[], &[])),
            turns: &[WORDS],
        },
    ]);
}

#[test]
fn a_turn_asks_at_most_twice() {
    assert_eq!(ASKS_PER_TURN, 2);
    const F: (&str, &str) = ("ask_form", FORM);
    const D: (&str, &str) = ("ask_decisions", DECISIONS);
    const BAD: (&str, &str) = ("ask_form", NO_TITLE);
    const U: (&str, &str) = ("ask_user", PROMPT);
    run(&[
        Case {
            name: "two answered, a third limited and not run",
            set: None,
            turns: &[Turn {
                steps: &[&[F, D, F]],
                want: &[App, App, AskLimit],
            }],
        },
        Case {
            name: "the count runs across steps",
            set: None,
            turns: &[Turn {
                steps: &[&[F], &[D], &[D], &[F]],
                want: &[App, App, AskLimit, AskLimit],
            }],
        },
        Case {
            name: "the third is limited before its input is read",
            set: None,
            turns: &[Turn {
                steps: &[&[F, D, BAD]],
                want: &[App, App, AskLimit],
            }],
        },
        Case {
            name: "an ask refused as invalid uses no slot",
            set: None,
            turns: &[Turn {
                steps: &[&[BAD], &[F, D, F]],
                want: &[AskInvalid, App, App, AskLimit],
            }],
        },
        Case {
            name: "ask_user is never limited, nor counted",
            set: None,
            turns: &[Turn {
                steps: &[&[U, F, U], &[D, U, U], &[F]],
                want: &[App, App, App, App, App, App, AskLimit],
            }],
        },
        Case {
            name: "the count starts again in a new turn",
            set: None,
            turns: &[
                Turn {
                    steps: &[&[F, D, D]],
                    want: &[App, App, AskLimit],
                },
                WORDS,
                Turn {
                    steps: &[&[D, F, F]],
                    want: &[App, App, AskLimit],
                },
            ],
        },
        Case {
            name: "with a set, its components only",
            set: Some((&[], &["ask_form"])),
            turns: &[Turn {
                steps: &[&[D, F, F, F]],
                want: &[Unknown, App, App, AskLimit],
            }],
        },
        Case {
            name: "words only",
            set: Some((&["show_table"], &["ask_form"])),
            turns: &[WORDS, WORDS],
        },
    ]);
}

#[test]
fn three_shows_and_two_asks_in_one_turn_are_all_allowed() {
    const T: (&str, &str) = ("show_table", TABLE);
    const C: (&str, &str) = ("show_chart", CHART);
    const F: (&str, &str) = ("ask_form", FORM);
    const D: (&str, &str) = ("ask_decisions", DECISIONS);
    run(&[
        Case {
            name: "in one step",
            set: None,
            turns: &[Turn {
                steps: &[&[T, C, T, F, D]],
                want: &[Shown, Shown, Shown, App, App],
            }],
        },
        Case {
            name: "interleaved, then over both limits",
            set: None,
            turns: &[Turn {
                steps: &[&[T, F, C, D, T, F, C]],
                want: &[Shown, App, Shown, App, Shown, AskLimit, DisplayLimit],
            }],
        },
        Case {
            name: "with a set, across turns",
            set: Some((
                &["show_table", "show_chart"],
                &["ask_form", "ask_decisions"],
            )),
            turns: &[
                Turn {
                    steps: &[&[T, F], &[C, D, T]],
                    want: &[Shown, App, Shown, App, Shown],
                },
                Turn {
                    steps: &[&[F, D, T, C, T]],
                    want: &[App, App, Shown, Shown, Shown],
                },
            ],
        },
    ]);
}

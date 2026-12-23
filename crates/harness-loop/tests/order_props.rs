// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Properties of the loop over generated scripts: the events of every run
//! keep their pairs and their order, a cancel at any point seals what is
//! open, and a reply's blocks are the deltas it streamed.

mod common;
use common::*;
use harness_core::*;
use harness_log::{ModelEvent, ModelStop};
use harness_loop::*;
use harness_tools::{ToolDone, ToolOutput};
use std::collections::BTreeMap;

const CASES: u64 = 200;

/// A small seeded generator for test loops.
pub struct Lcg(pub u64);
impl Lcg {
    /// The next number.
    pub fn draw(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }
    /// A number below `bound`.
    pub fn below(&mut self, bound: u32) -> u32 {
        self.draw() % bound.max(1)
    }
}

fn kit() -> Vec<ToolSpec> {
    vec![spec("look", ToolKind::Engine, &[], Concurrency::Parallel)]
}

/// Up to 6 steps, each with its text pieces and its calls: 1 to 3 calls
/// in every step but the last, which answers with no call.
fn script(r: &mut Lcg) -> Vec<(u32, u32)> {
    let n = 1 + r.below(6);
    let step = |r: &mut Lcg, last: bool| match last {
        true => (1 + r.below(3), 0),
        false => (r.below(3), 1 + r.below(3)),
    };
    (0..n).map(|i| step(r, i + 1 == n)).collect()
}

/// A run of a script that sends `Input::Cancel` in place of input number
/// `at`, and nothing after it.
struct Run {
    d: Driver,
    n: usize,
    at: Option<usize>,
}

impl Run {
    fn feed(&mut self, input: Input) -> bool {
        self.n += 1;
        if self.at == Some(self.n - 1) {
            self.d.send(Input::Cancel);
            return false;
        }
        self.d.send(input);
        true
    }

    fn model(&mut self, event: ModelEvent) -> bool {
        let step = self.d.step();
        self.feed(Input::Model { step, event })
    }
}

fn drive(script: &[(u32, u32)], at: Option<usize>) -> Run {
    let mut r = Run {
        d: Driver::new(kit()),
        n: 0,
        at,
    };
    let user = Input::User {
        memory: None,
        content: vec![Block::text("Look around.")],
        context: Some(ctx(None)),
    };
    if !r.feed(user) {
        return r;
    }
    for (k, &(texts, calls)) in script.iter().enumerate() {
        for i in 0..texts {
            if !r.model(ModelEvent::Text(format!("piece {k}.{i} "))) {
                return r;
            }
        }
        for c in 0..calls {
            let input = format!(r#"{{"n":{c}}}"#);
            let call = ModelEvent::ToolCall {
                tool: "look".into(),
                input,
            };
            if !r.model(call) {
                return r;
            }
        }
        let ran = r.d.runs.len();
        let stop = if calls > 0 {
            ModelStop::ToolUse
        } else {
            ModelStop::End
        };
        let usage = Usage {
            input_tokens: 100,
            output_tokens: 10,
            ..Usage::default()
        };
        if !r.model(ModelEvent::Done { stop, usage }) {
            return r;
        }
        assert_eq!(r.d.runs.len(), ran + calls as usize, "every call runs");
        let ids: Vec<CallId> = r.d.runs[ran..].iter().map(|x| x.0.call.clone()).collect();
        for call in ids {
            let output = ToolOutput::Done(ToolDone::ok("seen"));
            if !r.feed(Input::Tool { call, output }) {
                return r;
            }
        }
    }
    // The title step after the turn.
    if r.d.s.running() {
        r.d.reply("A look around");
    }
    r
}

/// Rule 1.6: every step.start has one step.end, every call one result,
/// every turn.start one turn.end, and seq is dense from 1.
fn closed(d: &Driver, what: &str) {
    let own = d.own();
    for (i, e) in own.iter().enumerate() {
        assert_eq!(e.seq, 1 + i as u64, "{what}: seq gap at {i}");
    }
    let mut steps: BTreeMap<StepId, (u32, u32)> = BTreeMap::new();
    let mut turns: BTreeMap<TurnId, (u32, u32)> = BTreeMap::new();
    for e in &own {
        match &e.event {
            Event::StepStart(_) => steps.entry(e.step.clone().unwrap()).or_default().0 += 1,
            Event::StepEnd(_) => steps.entry(e.step.clone().unwrap()).or_default().1 += 1,
            Event::TurnStart(_) => turns.entry(e.turn.clone().unwrap()).or_default().0 += 1,
            Event::TurnEnd(_) => turns.entry(e.turn.clone().unwrap()).or_default().1 += 1,
            _ => {}
        }
    }
    for (step, n) in steps {
        assert_eq!(n, (1, 1), "{what}: step {step}");
    }
    for (turn, n) in turns {
        assert_eq!(n, (1, 1), "{what}: turn {turn}");
    }
    d.check();
}

fn last_stop(d: &Driver) -> Option<TurnStop> {
    d.last_of(|e| match e {
        Event::TurnEnd(t) => Some(t.stop.clone()),
        _ => None,
    })
}

// T-RUN-01-1
#[test]
fn loop_events_keep_schema_order() {
    for seed in 1..=CASES {
        let mut r = Lcg(seed);
        let s = script(&mut r);
        let inputs = drive(&s, None).n;
        let at = r.below(inputs as u32 + 1) as usize;
        let run = drive(&s, Some(at));
        closed(&run.d, &format!("seed {seed}, cancel at {at}"));
        assert!(!run.d.s.running(), "seed {seed}");
    }
}

// T-RUN-01-4
#[test]
fn cancel_at_every_point_seals_calls() {
    // Three parallel calls, one finished: the other two are sealed.
    let mut d = Driver::new(kit());
    d.user("Look three times.");
    let three = [
        ("look", "{\"n\":0}"),
        ("look", "{\"n\":1}"),
        ("look", "{\"n\":2}"),
    ];
    d.call_tools(&three);
    assert_eq!(d.runs.len(), 3);
    let first = d.runs[0].0.call.clone();
    d.tool_ok(&first, "seen");
    d.send(Input::Cancel);
    let results: Vec<ToolResult> = (d.own().into_iter())
        .filter_map(|e| match &e.event {
            Event::ToolResult(r) => Some(r.clone()),
            _ => None,
        })
        .collect();
    let cancelled = results
        .iter()
        .filter(|r| r.outcome == ToolOutcome::Cancelled);
    assert_eq!(cancelled.count(), 2, "{results:?}");
    assert_eq!(last_stop(&d), Some(TurnStop::Cancelled));
    closed(&d, "three calls");

    for seed in 1..=CASES {
        let s = script(&mut Lcg(seed));
        let inputs = drive(&s, None).n;
        for at in 0..=inputs {
            let run = drive(&s, Some(at));
            let what = format!("seed {seed}, cancel at {at}");
            closed(&run.d, &what);
            // A cancel inside the turn ends it cancelled.
            if at > 0 && at < inputs {
                assert_eq!(last_stop(&run.d), Some(TurnStop::Cancelled), "{what}");
            }
        }
    }
}

// T-RUN-20-1
#[test]
fn assistant_content_equals_joined_deltas() {
    for seed in 1..=CASES {
        let mut r = Lcg(seed);
        let mut d = Driver::new(vec![]);
        d.user("Think and answer.");
        let n = 1 + r.below(200);
        // The reply says something, so it is not empty.
        d.model(ModelEvent::Text("a".into()));
        for i in 1..n {
            let len = r.below(4) as usize;
            let text: String = "xyz ".chars().cycle().skip(i as usize).take(len).collect();
            let event = match r.below(2) {
                0 => ModelEvent::Text(text),
                _ => ModelEvent::Reasoning(text),
            };
            d.model(event);
        }
        let step = d.step();
        d.done(ModelStop::End);
        let mut joined: BTreeMap<u32, String> = BTreeMap::new();
        for o in &d.outs {
            if let Output::Delta(x) = o {
                if x.step == step && matches!(x.kind, DeltaKind::Text | DeltaKind::Reasoning) {
                    assert!(!x.text.is_empty(), "seed {seed}: an empty delta");
                    joined.entry(x.block).or_default().push_str(&x.text);
                }
            }
        }
        let content = d.own().into_iter().find_map(|e| match &e.event {
            Event::Assistant(a) if e.step.as_ref() == Some(&step) => Some(a.content.clone()),
            _ => None,
        });
        let content = content.expect("the reply");
        assert_eq!(joined.len(), content.len(), "seed {seed}");
        for (i, b) in content.iter().enumerate() {
            let text = match b {
                Block::Text { text } | Block::Reasoning { text, .. } => text,
                other => panic!("seed {seed}: {other:?}"),
            };
            assert_eq!(
                Some(text),
                joined.get(&(i as u32)),
                "seed {seed}, block {i}"
            );
        }
    }
}

/// A log cut anywhere loads to a valid one: what was open is sealed with
/// nothing run, and loading the sealed log writes nothing.
#[test]
fn cut_log_seals_to_valid_log() {
    for seed in 1..=CASES / 8 {
        let whole = drive(&script(&mut Lcg(seed)), None).d;
        let events = whole.s.events().to_vec();
        for cut in 1..=events.len() {
            let what = format!("seed {seed}, cut at {cut}");
            let load = |log: &[SessionEvent]| {
                let cfg = Config::new(preset("test"), None, kit());
                let id = whole.s.id().clone();
                Session::resume(cfg, id, log.to_vec(), whole.now + 1)
            };
            let (s, outs) = load(&events[..cut]);
            assert!(!s.running(), "{what}");
            for o in &outs {
                assert!(
                    matches!(o, Output::Event(_) | Output::Idle),
                    "{what}: {o:?}"
                );
            }
            assert_eq!(s.events()[..cut], events[..cut], "{what}");
            let sealed = s.events().to_vec();
            let d = Driver {
                s,
                now: whole.now,
                requests: Vec::new(),
                runs: Vec::new(),
                outs,
            };
            closed(&d, &what);
            let (again, outs) = load(&sealed);
            assert_eq!(outs, [], "{what}: loaded again");
            assert_eq!(again.events(), &sealed[..], "{what}");
        }
    }
}

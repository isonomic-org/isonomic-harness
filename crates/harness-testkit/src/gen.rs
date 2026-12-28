// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Seeded session logs for property tests of history, the view and
//! compaction: turns with tool calls and long results, multi-step
//! replies, rejected turns, a continued reply, memory blocks, title and
//! summary steps, and `compacted` events with trims, summaries and the
//! fixed note. Each log is scripted with the [`Recorder`], so it is a log
//! the loop could have written.

use crate::recorder::{Ctx, Recorder};
use crate::tools;
use harness_core::*;

/// The text of turns left out behind the fixed note (harness-log's
/// `NOT_SHOWN`, which this crate cannot name).
pub const NOTE: &str = "Earlier messages are not shown to the model.";

/// A small seeded generator for test loops.
#[derive(Clone, Debug)]
pub struct Lcg(pub u64);

impl Lcg {
    /// The next number.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }

    /// A number below `bound` (0 when `bound` is 0).
    pub fn below(&mut self, bound: u32) -> u32 {
        self.next() % bound.max(1)
    }

    /// True `percent` times in a hundred.
    pub fn chance(&mut self, percent: u32) -> bool {
        self.below(100) < percent
    }
}

/// What a generated log may hold.
#[derive(Clone, Debug)]
pub struct Shape {
    /// At most this many turns (at least one).
    pub turns: u32,
    /// Up to this many `compacted` events.
    pub compactions: u32,
    /// Turns that end rejected or refused.
    pub rejected: bool,
    /// One continued reply.
    pub continues: bool,
    /// Memory blocks and steps that withhold memory.
    pub memory: bool,
    /// End inside an open turn whose next step is a reply step.
    pub open: bool,
    /// A later reply step may offer another tool list.
    pub tool_changes: bool,
}

impl Default for Shape {
    fn default() -> Self {
        Shape {
            turns: 60,
            compactions: 3,
            rejected: true,
            continues: true,
            memory: true,
            open: true,
            tool_changes: true,
        }
    }
}

struct Gen {
    r: Recorder,
    cx: Ctx,
    lcg: Lcg,
    calls: u32,
    done: Vec<TurnId>,
    summarized: usize,
    long: Vec<CallId>,
    cut: Option<Seq>,
    tools_sent: bool,
}

/// A log from `seed` within `shape`. The last event of an open log is
/// the open turn's last event before its next reply step.
pub fn log(seed: u64, shape: &Shape) -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let start = crate::fixtures::build::interactive_start("chat", "chat", Profile::Standard);
    let mut cx = r.session(start, "local:small");
    r.preset_prompt(&mut cx, "You are a test assistant. Answer briefly.");
    let mut g = Gen {
        r,
        cx,
        lcg: Lcg(seed),
        calls: 0,
        done: Vec::new(),
        summarized: 0,
        long: Vec::new(),
        cut: None,
        tools_sent: false,
    };
    let turns = 1 + g.lcg.below(shape.turns.max(1));
    let mut compactions = shape.compactions;
    let mut continues = shape.continues;
    for i in 0..turns {
        let last = i + 1 == turns;
        if let (true, Some(seq)) = (continues, g.cut) {
            continues = false;
            g.continued(seq);
            continue;
        }
        if shape.rejected && g.lcg.chance(8) {
            g.rejected(shape);
            continue;
        }
        g.turn_start(shape);
        if compactions > 0 && g.lcg.chance(15) {
            compactions -= 1;
            g.compact();
        }
        if last && shape.open {
            if g.lcg.chance(50) {
                g.step(shape, true);
            }
            break;
        }
        let steps = 1 + g.lcg.below(3);
        for s in 0..steps {
            g.step(shape, s + 1 < steps);
        }
        g.r.end_turn(&mut g.cx, TurnStop::Done, None);
        g.done.extend(g.cx.turn.clone());
        if i == 0 && g.lcg.chance(50) {
            g.r.title_step(&mut g.cx, "A test chat");
        }
    }
    g.r.finish()
}

impl Gen {
    fn text(&mut self, words: u32) -> String {
        const WORDS: &[&str] = &[
            "note", "the", "plan", "日本", "été", "ok,", "שלום", "42", "{x}",
        ];
        let n = 1 + self.lcg.below(words);
        let w: Vec<&str> = (0..n)
            .map(|_| WORDS[self.lcg.below(WORDS.len() as u32) as usize])
            .collect();
        w.join(" ")
    }

    fn turn_start(&mut self, shape: &Shape) {
        self.r.turn(&mut self.cx, Cause::User, None);
        let text = self.text(30);
        self.r.user(&mut self.cx, &text);
        if self.lcg.chance(30) {
            self.context(shape);
        }
    }

    fn context(&mut self, shape: &Shape) {
        let memory = if shape.memory && self.lcg.chance(50) {
            let n = 1 + self.lcg.below(3);
            (0..n)
                .map(|k| MemoryRef {
                    id: MemoryId::from(format!("mem_{k:04}").as_str()),
                    revision: 1 + self.lcg.below(3),
                    hash: format!("{:064x}", self.lcg.next()),
                })
                .collect()
        } else {
            Vec::new()
        };
        let text = match self.lcg.chance(20) {
            true => String::new(),
            false => "Current date: Saturday, 14 November 2026.".to_owned(),
        };
        let policy = (!memory.is_empty()).then_some(MemoryPolicy::Used);
        let ev = Event::System(System {
            untrusted: false,
            memory_layout: None,
            origin: SystemOrigin::Context,
            text,
            context: None,
            memory,
            memory_policy: policy,
        });
        self.r.emit(&self.cx, ev);
    }

    fn rejected(&mut self, shape: &Shape) {
        self.turn_start(shape);
        let stop = match self.lcg.chance(50) {
            true => TurnStop::Rejected,
            false => TurnStop::Refused,
        };
        self.r.end_turn(&mut self.cx, stop, Some("Not allowed."));
    }

    fn continued(&mut self, seq: Seq) {
        self.cut = None;
        self.r.turn(&mut self.cx, Cause::Continue, None);
        self.r.step(&mut self.cx, Purpose::Reply, None);
        let text = self.text(10);
        let content = vec![Block::text(text)];
        self.r
            .reply(&mut self.cx, content, StopReason::End, Some(seq));
        self.r.end_step(&mut self.cx, StepOutcome::Complete);
        self.r.end_turn(&mut self.cx, TurnStop::Done, None);
        self.done.extend(self.cx.turn.clone());
    }

    /// One reply step: with calls when `calls`, else a closing reply.
    fn step(&mut self, shape: &Shape, calls: bool) {
        let tools = match (self.tools_sent, self.lcg.chance(5)) {
            (false, _) => Some(vec![tools::read_note(), tools::search_notes()]),
            (true, true) if shape.tool_changes => Some(vec![tools::read_note()]),
            _ => None,
        };
        self.tools_sent = true;
        self.r.step(&mut self.cx, Purpose::Reply, tools);
        if shape.memory && self.lcg.chance(15) {
            if let Some(Event::StepStart(s)) = self.r.events.last_mut().map(|e| &mut e.event) {
                s.memory_policy = Some(MemoryPolicy::Withheld);
            }
        }
        let reasoning = Block::Reasoning {
            text: "thinking".into(),
            elapsed_ms: None,
        };
        let mut content = vec![Block::text(self.text(12))];
        if self.lcg.chance(20) {
            content.insert(0, reasoning);
        }
        if !calls {
            let cut = self.lcg.chance(10);
            let stop = if cut {
                StopReason::MaxTokens
            } else {
                StopReason::End
            };
            let seq = self.r.reply(&mut self.cx, content, stop, None);
            self.cut = cut.then_some(seq);
            self.r.end_step(&mut self.cx, StepOutcome::Complete);
            return;
        }
        self.r
            .reply(&mut self.cx, content, StopReason::ToolUse, None);
        let n = 1 + self.lcg.below(2);
        let ids: Vec<String> = (0..n).map(|_| self.next_call()).collect();
        for id in &ids {
            let input = Value::object([("id", Value::from(id.as_str()))]);
            let c = crate::fixtures::build::call(id, &tools::read_note(), input, None);
            self.r.call(&mut self.cx, c);
        }
        for id in &ids {
            let bytes = match self.lcg.chance(40) {
                true => 2_000 + self.lcg.below(7_000),
                false => 20 + self.lcg.below(300),
            };
            let line = "line of a note with words and 123\n";
            let body: String = line.repeat(bytes as usize / line.len() + 1);
            let content = vec![Block::text(&body[..bytes as usize])];
            if bytes > 1_000 {
                self.long.push(CallId::from(id.as_str()));
            }
            let res = crate::fixtures::build::result(id, ToolOutcome::Ok, content);
            self.r.result(&mut self.cx, res, 10);
        }
        self.r.end_step(&mut self.cx, StepOutcome::ToolCalls);
    }

    fn next_call(&mut self) -> String {
        self.calls += 1;
        format!("cal_{:04}", self.calls)
    }

    /// A `compacted` event before the open turn's first reply step:
    /// trims, a summary step and its summary, or the fixed note.
    fn compact(&mut self) {
        let through = self.r.events.last().map(|e| e.seq).unwrap_or_default();
        let k = self.lcg.below(3) as usize;
        let trimmed: Vec<Trim> = self
            .long
            .drain(..k.min(self.long.len()))
            .map(|call| Trim {
                call,
                original_bytes: 2_000,
                head_bytes: 400,
                tail_bytes: 200,
            })
            .collect();
        let open = self.done.len() - self.summarized;
        let take = match open {
            0 => 0,
            n => self.lcg.below(n as u32 + 1) as usize,
        };
        let summary = (take > 0).then(|| {
            let turns = self.done[..self.summarized + take].to_vec();
            self.summarized += take;
            let text = match self.lcg.chance(50) {
                true => NOTE.to_owned(),
                false => {
                    self.r.step(&mut self.cx, Purpose::Summary, None);
                    let text = self.text(20);
                    let content = vec![Block::text(text.clone())];
                    self.r.reply(&mut self.cx, content, StopReason::End, None);
                    self.r.end_step(&mut self.cx, StepOutcome::Complete);
                    text
                }
            };
            // A model's summary carries its newest turn's typed text on
            // every other take.
            let carry = match text != NOTE && take % 2 == 0 {
                true => turns.last().cloned().into_iter().collect(),
                false => Vec::new(),
            };
            Summary { text, turns, carry }
        });
        let c = Compacted {
            through_seq: through,
            trimmed,
            summary,
            tokens_before: 9_000,
            tokens_after: 4_000,
        };
        self.r.emit(&self.cx, Event::Compacted(c));
    }
}

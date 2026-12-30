// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! rewind: a session whose second turn writes a file, then a rewind to
//! before that turn in mode `both` (revision 10): the fork with reason
//! `rewind` and, in it, the `session.rewind` event that names the call
//! whose change was put back.

use super::build::*;
use super::script::*;
use crate::tools;
use harness_core::*;

pub fn record() -> Vec<SessionEvent> {
    let mut x = Script::on_test(Profile::Standard);
    x.ask("What is in the Design folder?");
    let began = x.step(None, true);
    x.answer(began, "It holds a.txt.", usage(60, 6));
    x.end_turn();
    x.r.emit_title(
        &mut x.s,
        "What is in the Design folder",
        TitleSource::Heuristic,
    );
    let fork_seq = x.r.events.last().map_or(0, |e| e.seq);
    let after = x.s.turn.clone();

    x.ask("Write b.txt with the word new.");
    let before = x.s.turn.clone().expect("the turn is open");
    let write = tools::kit_fakes().remove(2).0;
    let began = x.step(Some(vec![write.clone()]), true);
    x.reply(began, "", StopReason::ToolUse, usage(80, 12));
    let input = Value::object([
        ("path", Value::from("Design/b.txt")),
        ("text", Value::from("new")),
    ]);
    x.r.call(&mut x.s, call("cal_0001", &write, input, None));
    let mut done = result("cal_0001", ToolOutcome::Ok, text("Wrote Design/b.txt."));
    done.meta = Some(Value::object([
        ("path", Value::from("Design/b.txt")),
        ("pre_image", Value::from("chg_0001")),
        ("created", Value::Bool(true)),
        ("added", Value::from(1u64)),
    ]));
    x.r.result(&mut x.s, done, 3);
    x.end_step(began, StepOutcome::ToolCalls, Some(usage(80, 12)));
    let began = x.step(None, true);
    x.answer(began, "Done.", usage(100, 2));
    x.end_turn();

    x.r.advance(60_000);
    let mut f = interactive(&mut x.r, "chat", "test", Profile::Standard);
    let forked = Forked {
        from: x.s.session.clone(),
        at_seq: fork_seq,
        after_turn: after,
        reason: ForkReason::Rewind,
    };
    x.r.emit(&f, Event::Forked(forked));
    let rewound = Rewound {
        rewind: "rwd_0001".into(),
        before,
        what: RewindWhat::Both,
        from: Some(x.s.session.clone()),
        undone: vec![CallId::from("cal_0001")],
        kept: 0,
        not_reversible: 0,
        stopped: 0,
        undoes: None,
        by: by(DeciderScope::Shell, None),
    };
    x.r.emit(&f, Event::Rewound(rewound));
    f.turn = None;
    x.r.finish()
}

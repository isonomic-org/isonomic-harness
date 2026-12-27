// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The connections suite: what any [`Connections`] service must do for
//! the connectors kit. A bench gives the service, one ready connection
//! and a way to arrange each condition; a condition it cannot arrange
//! skips its case under the condition's name.

use crate::services::{ConnCall, Connections};
use harness_core::contract::{wait, Tally};
use harness_core::future::BoxFuture;
use harness_core::kits::connectors::connection_errors as code;
use harness_core::*;
use harness_tools::{AskForm, AskReply, Asker};
use std::sync::{Arc, Mutex};

/// Cases of [`tally`].
pub const CASES: usize = 9;

/// A condition a case needs the bench to arrange.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    /// The connection went offline.
    Offline,
    /// The connection needs the person to sign in.
    NeedsSignIn,
    /// The operation was withdrawn.
    Withdrawn,
    /// The operation asks the person one question first.
    Asks,
    /// The operation never answers until it is cancelled.
    Hangs,
    /// The owner's operations changed.
    OperationsChanged,
}

/// What the suite runs against.
pub trait Bench {
    /// A fresh service with one ready connection of [`Bench::owner`].
    fn service(&mut self) -> Arc<dyn Connections>;
    /// The owner of the connection.
    fn owner(&self) -> AppId;
    /// The connection's handle and one of its operations.
    fn target(&self) -> (String, String);
    /// Arrange `c` on the last service made; `false` when it cannot.
    fn arrange(&mut self, c: Condition) -> bool;
}

/// An asker that answers every question with `reply` and counts them.
#[derive(Debug)]
pub struct Answers {
    reply: AskReply,
    /// The forms it was shown.
    pub shown: Mutex<Vec<AskForm>>,
}

impl Answers {
    /// An asker answering `reply`.
    pub fn new(reply: AskReply) -> Arc<Self> {
        Arc::new(Self {
            reply,
            shown: Mutex::new(Vec::new()),
        })
    }

    /// How many questions it was asked.
    pub fn asked(&self) -> usize {
        self.shown.lock().map_or(0, |s| s.len())
    }
}

impl Asker for Answers {
    fn ask(&self, form: AskForm) -> BoxFuture<'_, AskReply> {
        if let Ok(mut s) = self.shown.lock() {
            s.push(form);
        }
        harness_core::future::ready(self.reply.clone())
    }
}

fn call(b: &dyn Bench, asker: Option<Arc<dyn Asker>>) -> ConnCall {
    let (handle, operation) = b.target();
    ConnCall {
        owner: b.owner(),
        session: SessionId::new("ses_c1"),
        call: CallId::new("cal_c1"),
        handle,
        operation,
        input: Value::object(Vec::<(String, Value)>::new()),
        deadline_ms: 60_000,
        asker,
    }
}

fn code_of(r: Result<Value, crate::services::ServiceError>) -> String {
    r.err().map(|e| e.code).unwrap_or_default()
}

/// Run the suite.
pub fn tally(b: &mut dyn Bench) -> Tally {
    let mut t = Tally::new();
    t.case("list_names_what_calls_accept", || {
        let svc = b.service();
        let owner = b.owner();
        for c in wait(svc.list(&owner)) {
            for op in &c.operations {
                let mut one = call(b, None);
                (one.handle, one.operation) = (c.handle.clone(), op.clone());
                assert!(wait(svc.call_with(one)).is_ok(), "{}.{op}", c.handle);
            }
        }
    });
    t.case("unknown_handle_is_refused", || {
        let svc = b.service();
        let mut one = call(b, None);
        one.handle = "nobody-9".into();
        assert_eq!(code_of(wait(svc.call_with(one))), code::DENIED);
    });
    let mut refused = |b: &mut dyn Bench, name, cond, want: &str| {
        let svc = b.service();
        let owner = b.owner();
        let _ = wait(svc.list(&owner));
        if !b.arrange(cond) {
            return t.skip(name, condition_name(cond));
        }
        t.case(name, || {
            assert_eq!(code_of(wait(svc.call_with(call(b, None)))), want)
        });
    };
    refused(
        b,
        "state_change_between_list_and_call",
        Condition::Offline,
        code::OFFLINE,
    );
    refused(
        b,
        "needs_sign_in_runs_nothing",
        Condition::NeedsSignIn,
        code::NEEDS_AUTH,
    );
    refused(
        b,
        "withdrawn_operation_answers_gone",
        Condition::Withdrawn,
        code::GONE,
    );
    asks(b, &mut t);
    cancels(b, &mut t);
    let svc = b.service();
    let before = svc.revision();
    match b.arrange(Condition::OperationsChanged) {
        true => t.case("revision_moves_when_operations_change", || {
            assert!(svc.revision() > before);
        }),
        false => t.skip("revision_moves_when_operations_change", "OperationsChanged"),
    }
    t
}

fn condition_name(c: Condition) -> &'static str {
    match c {
        Condition::Offline => "Offline",
        Condition::NeedsSignIn => "NeedsSignIn",
        Condition::Withdrawn => "Withdrawn",
        Condition::Asks => "Asks",
        Condition::Hangs => "Hangs",
        Condition::OperationsChanged => "OperationsChanged",
    }
}

fn asks(b: &mut dyn Bench, t: &mut Tally) {
    for (name, reply) in [
        ("call_that_asks_continues_with_the_answer", true),
        ("declined_question_fails_the_call", false),
    ] {
        let svc = b.service();
        if !b.arrange(Condition::Asks) {
            t.skip(name, "Asks");
            continue;
        }
        t.case(name, || {
            let answer = match reply {
                true => AskReply::Accept(vec![("date".into(), Value::from("2027-01-05"))]),
                false => AskReply::Decline,
            };
            let asker = Answers::new(answer);
            let got = wait(svc.call_with(call(b, Some(asker.clone()))));
            assert_eq!(asker.asked(), 1);
            match reply {
                true => assert!(got.is_ok(), "{got:?}"),
                false => assert_eq!(code_of(got), code::DECLINED),
            }
        });
    }
}

fn cancels(b: &mut dyn Bench, t: &mut Tally) {
    let svc = b.service();
    if !b.arrange(Condition::Hangs) {
        return t.skip("cancel_sends_one_notice", "Hangs");
    }
    t.case("cancel_sends_one_notice", || {
        let one = call(b, None);
        let (session, id) = (one.session.clone(), one.call.clone());
        let pending = svc.call_with(one);
        let ended = std::thread::scope(|s| {
            let waiter = s.spawn(move || wait(pending).is_err());
            std::thread::sleep(std::time::Duration::from_millis(20));
            svc.cancel(&session, &id);
            waiter.join().unwrap_or(false)
        });
        assert!(ended, "a cancelled call ends");
    });
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The three connection tools. A call is checked before the service is
//! asked, in order: the handle, the operation, the routing, the state,
//! the input; then it is sent with its deadline and the asker.

use super::list::{is_read, list_text, Listed};
use super::Shared;
use crate::services::{ConnCall, ConnState, Connection, Operation, ServiceError};
use harness_core::future::BoxFuture;
use harness_core::kits::connectors::{connection_errors as code, connection_spec, member};
use harness_core::kits::tool_errors;
use harness_core::offer::KitMember;
use harness_core::*;
use harness_tools::repair::{cut_text, distance};
use harness_tools::{coerce, guard, parse_input, InputText, Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

/// The most bytes of a service's error message passed on.
const MESSAGE_MAX: usize = 500;
/// The listing's cap when the session sets none.
const LIST_CAP: usize = 8 * 1024;

#[derive(Clone, Copy, PartialEq)]
enum Which {
    List,
    Read,
    Act,
}

/// `connections`, `connection_read` or `connection_act`.
pub struct ConnTool {
    which: Which,
    shared: Arc<Shared>,
}

pub(super) fn tools(shared: &Arc<Shared>) -> Vec<Arc<dyn Tool>> {
    [Which::List, Which::Read, Which::Act]
        .into_iter()
        .map(|which| {
            Arc::new(ConnTool {
                which,
                shared: shared.clone(),
            }) as Arc<dyn Tool>
        })
        .collect()
}

fn done(d: ToolDone) -> ToolOutput {
    ToolOutput::Done(d)
}

fn failed(code: &str, text: &str, meta: Option<Value>) -> ToolOutput {
    let mut d = ToolDone::error(code, text);
    d.meta = meta;
    done(d)
}

/// `text` cut to at most `max` bytes at a character boundary.
fn cut(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// The operation `written` names: exact, else the one operation whose
/// name differs only by case, hyphen or underscore.
fn operation<'a>(ops: &'a [Operation], written: &str) -> Option<&'a Operation> {
    if let Some(op) = ops.iter().find(|o| o.name == written) {
        return Some(op);
    }
    let fold = |s: &str| s.to_lowercase().replace('-', "_");
    let near: Vec<&Operation> = ops
        .iter()
        .filter(|o| fold(&o.name) == fold(written))
        .collect();
    (near.len() == 1).then(|| near[0])
}

/// Up to three operation names nearest `written`.
fn nearest(ops: &[Operation], written: &str) -> String {
    let mut by: Vec<(usize, &str)> = ops
        .iter()
        .map(|o| (distance(&o.name, written), o.name.as_str()))
        .collect();
    by.sort();
    let names: Vec<&str> = by.into_iter().take(3).map(|(_, n)| n).collect();
    names.join(", ")
}

impl ConnTool {
    fn name(&self) -> &'static str {
        match self.which {
            Which::List => "connections",
            Which::Read => "connection_read",
            Which::Act => "connection_act",
        }
    }

    async fn list(&self, input: &Value, cx: &ToolCtx) -> ToolOutput {
        let snap = self
            .shared
            .snapshot(&cx.app, &cx.session, cx.turn.as_ref())
            .await;
        if snap.is_empty() {
            let msg = "Nothing is connected. The person can connect apps in settings.";
            return failed(code::NONE, msg, None);
        }
        let find = input.get("find").and_then(Value::as_str).unwrap_or("");
        let part = match input.get("part") {
            Some(Value::Number(Number::Unsigned(n))) => *n as usize,
            Some(Value::Number(Number::Float(f))) if f.fract() == 0.0 && *f >= 0.0 => *f as usize,
            Some(_) => 0,
            None => 1,
        };
        let cap = cx.result_cap.unwrap_or(LIST_CAP);
        match list_text(&snap, find, cap, part) {
            Ok(text) => done(ToolDone::ok(text)),
            Err(n) => failed(
                tool_errors::INPUT,
                &format!("The list has {n} parts."),
                None,
            ),
        }
    }

    /// The refusal of a call sent to the wrong tool, if any: only a
    /// reviewed connector's reading operations go through
    /// `connection_read`, and those never through `connection_act`.
    fn misrouted(&self, conn: &Connection, op: &Operation) -> Option<String> {
        let label = &conn.label;
        let name = &op.name;
        match (self.which, conn.verified, is_read(conn, op)) {
            (Which::Read, false, _) => Some(format!(
                "{label} is not a reviewed connector: use connection_act."
            )),
            (Which::Read, true, false) => Some(format!(
                "\"{name}\" can change something in {label}: use connection_act."
            )),
            (Which::Act, _, true) => Some(format!(
                "\"{name}\" only reads {label}: use connection_read."
            )),
            _ => None,
        }
    }

    /// The operation's input as an object, or the refusal's code and
    /// text.
    fn input_of(&self, input: &Value, op: &Operation) -> Result<Value, (&'static str, String)> {
        let not_object = || {
            let msg = format!("The input to {} must be a JSON object.", self.name());
            (tool_errors::INPUT, msg)
        };
        let given = match input.get("input") {
            None | Some(Value::Null) => Value::object(Vec::<(String, Value)>::new()),
            Some(Value::String(text)) => match parse_input(text, false) {
                InputText::Parsed { input, .. } => input,
                InputText::Empty => Value::object(Vec::<(String, Value)>::new()),
                InputText::Cut => return Err((tool_errors::CUT, cut_text(self.name()))),
                InputText::Bad(_) => return Err(not_object()),
            },
            Some(other) => other.clone(),
        };
        if !matches!(given, Value::Object(_)) {
            return Err(not_object());
        }
        let spec = ToolSpec {
            name: op.name.clone(),
            description: String::new(),
            input_schema: op.input_schema.clone(),
            kind: ToolKind::Client,
            effects: Vec::new(),
            concurrency: Concurrency::Serial,
            scope: None,
        };
        let (fixed, _) = coerce(&spec, &given);
        guard(&spec, &fixed, None)
            .map(|()| fixed)
            .map_err(|f| (tool_errors::INPUT, f.message))
    }

    async fn run(&self, input: &Value, cx: &ToolCtx) -> ToolOutput {
        let text = |k: &str| {
            input
                .get(k)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
        };
        let (Some(handle), Some(written)) = (text("connection"), text("operation")) else {
            let msg = format!(
                "{} needs the fields `connection` and `operation`.",
                self.name()
            );
            return failed(tool_errors::INPUT, &msg, None);
        };
        let snap = self
            .shared
            .snapshot(&cx.app, &cx.session, cx.turn.as_ref())
            .await;
        let Some(Listed {
            connection: conn,
            operations,
        }) = snap.iter().find(|l| l.connection.handle == handle)
        else {
            let msg = format!("There is no connection {handle}. List the connections.");
            return failed(code::DENIED, &msg, None);
        };
        let label = conn.label.as_str();
        let Some(op) = operation(operations, written) else {
            let msg = format!(
                "{label} has no operation {written}. It has: {}.",
                nearest(operations, written)
            );
            return failed(code::DENIED, &msg, None);
        };
        let meta = |needs: bool| {
            let mut m = vec![
                ("connection", Value::from(handle)),
                ("label", Value::from(label)),
            ];
            match needs {
                true => m.push(("needs", Value::from("sign_in"))),
                false => m.push(("operation", Value::from(op.name.as_str()))),
            }
            Some(Value::object(m))
        };
        if let Some(msg) = self.misrouted(conn, op) {
            return failed(code::DENIED, &msg, meta(false));
        }
        match conn.state {
            ConnState::NeedsSignIn => {
                return failed(code::NEEDS_AUTH, &needs_text(label), meta(true))
            }
            ConnState::Offline => return failed(code::OFFLINE, &offline_text(label), meta(false)),
            ConnState::Ready => {}
        }
        let args = match self.input_of(input, op) {
            Ok(a) => a,
            Err((code, text)) => return failed(code, &text, None),
        };
        let service = &self.shared.service;
        let call = ConnCall {
            owner: cx.app.clone(),
            session: cx.session.clone(),
            call: cx.call.clone(),
            handle: handle.into(),
            operation: op.name.clone(),
            input: args,
            deadline_ms: self.shared.deadline_ms(&cx.app, Some(handle)),
            asker: cx.asker.clone(),
        };
        match service.call_with(call).await {
            Ok(Value::String(s)) => done(ToolDone {
                meta: meta(false),
                ..ToolDone::ok(s)
            }),
            Ok(v) => done(ToolDone {
                meta: meta(false),
                ..ToolDone::ok(serde_json::to_string(&v).unwrap_or_default())
            }),
            Err(e) => self.service_error(e, conn, op, meta),
        }
    }

    fn service_error(
        &self,
        e: ServiceError,
        conn: &Connection,
        op: &Operation,
        meta: impl Fn(bool) -> Option<Value>,
    ) -> ToolOutput {
        let code = match e.code.starts_with("connection.") {
            true => e.code.clone(),
            false => format!("connection.{}", e.code),
        };
        let label = &conn.label;
        let text = match code.as_str() {
            code::NEEDS_AUTH => return failed(&code, &needs_text(label), meta(true)),
            code::OFFLINE => offline_text(label),
            code::GONE => format!("{} is no longer offered by {label}. List the connections again.", op.name),
            code::DECLINED => format!(
                "{label} needed an answer from the person and did not get one. The call did not finish."
            ),
            _ => cut(&e.message, MESSAGE_MAX).to_owned(),
        };
        failed(&code, &text, meta(false))
    }
}

fn needs_text(label: &str) -> String {
    format!("{label} needs the person to sign in again. Ask them to do it in settings; you cannot.")
}

fn offline_text(label: &str) -> String {
    format!("{label} cannot be reached right now.")
}

impl Tool for ConnTool {
    fn spec(&self) -> ToolSpec {
        connection_spec(self.name())
            .map(|s| s.tool_spec())
            .unwrap_or_else(|| unreachable!("a connection tool"))
    }

    fn offered(&self, app: &AppId) -> bool {
        self.shared.service.offered(app)
    }

    fn kit(&self) -> Option<KitMember> {
        member(self.name())
    }

    fn keeps(&self) -> bool {
        self.which != Which::List
    }

    fn timeout_ms(&self, input: &Value, cx: &ToolCtx) -> Option<u64> {
        let handle = input.get("connection").and_then(Value::as_str);
        Some(self.shared.deadline_ms(&cx.app, handle))
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            match self.which {
                Which::List => self.list(input, cx).await,
                _ => self.run(input, cx).await,
            }
        })
    }
}

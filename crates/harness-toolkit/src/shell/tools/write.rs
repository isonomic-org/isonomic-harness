// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `process_write`: text and a key to the input of a running process,
//! checked whole before any approval, then the output it gave until it
//! settled.

use super::super::floor::check_typed;
use super::super::keys::{key_bytes, Key, KeyBytes};
use super::super::prompt::is_secret_prompt;
use super::super::{ExecError, Typed, Typist, Wait};
use super::card::{tail_lines, write_card};
use super::reply::{Facts, Reply};
use super::{fail, shown_whole, text, Guard, Plan, ShellTool};
use harness_core::access::Access;
use harness_core::shell::{errors as code, CARD_BYTES, SETTLE_MAX_MS, SETTLE_QUIET_MS};
use harness_core::Value;
use harness_tools::{ToolCtx, ToolDone};

impl ShellTool {
    /// The checks of a write, in order, then the card: the ten of the
    /// contract, with the command floor before the password prompt.
    pub(super) fn resolve_write(&self, input: &Value, cx: &ToolCtx) -> Result<Access, ExecError> {
        let p = self.named(input, cx)?;
        let id = p.id.as_str();
        if !p.running {
            return Err(ExecError::new(code::ENDED, format!("{id} has ended.")));
        }
        if !p.takes_input {
            let with = self.kit.session(&cx.session, |s| s.with_input.contains(id));
            let message = if with {
                format!("{id} takes no more input. Its input was closed.")
            } else {
                format!("{id} was started without input. Start it again with input true.")
            };
            return Err(ExecError::new(code::NO_INPUT, message));
        }
        let typed = text(input, "text");
        let key = match input.get("key").and_then(Value::as_str) {
            None if typed.is_empty() => {
                return Err(ExecError::new(
                    "tool.input",
                    "Give text or a key. To only read, use process_read.",
                ))
            }
            None => Key::Enter,
            Some(name) => Key::parse(name).ok_or_else(|| {
                ExecError::new(
                    "tool.input",
                    "The keys are enter, none, tab, escape, up, down, ctrl-c, ctrl-d.",
                )
            })?,
        };
        shown_whole("text", typed)?;
        // Typed text runs where a shell reads it: the floor holds for it
        // as for a command.
        if let Some(floor) = check_typed(typed) {
            return Err(ExecError::new(code::FORBIDDEN, floor.refusal()));
        }
        let tail = self.waiting_on(cx, id)?;
        let preview = write_card(&p, cx.now, &tail, typed, key);
        let access = self
            .kit
            .execute(self.spec, cx, self.scope_of(cx, &p.folder), preview);
        let plan = Plan::Write {
            id: p.id.clone(),
            scope: p.folder.clone(),
            text: typed.to_owned(),
            key,
            terminal: p.terminal,
        };
        self.kit.keep(cx, plan);
        Ok(access)
    }

    /// The cleaned end of what the process shows, for the card; refused
    /// when its last line asks for a password, which only the person
    /// types.
    fn waiting_on(&self, cx: &ToolCtx, id: &str) -> Result<String, ExecError> {
        let tail = tail_lines(&self.kit.backend.peek(&cx.session, id, CARD_BYTES * 4));
        let last = tail.lines().rev().find(|l| !l.trim().is_empty());
        if last.is_some_and(is_secret_prompt) {
            return Err(ExecError::new(
                code::SECRET_PROMPT,
                format!("{id} is asking for a password. The person can type it; wait with process_read."),
            ));
        }
        Ok(tail)
    }

    /// What is sent: the text with the key's bytes, or the text and then
    /// the interrupt or the end of input.
    fn typed(text: &str, key: Key, terminal: bool) -> Vec<Typed> {
        let mut bytes = text.as_bytes().to_vec();
        let last = match (key, key_bytes(key, terminal)) {
            (Key::CtrlC, _) => Some(Typed::Interrupt),
            (Key::CtrlD, _) => Some(Typed::EndOfInput),
            (_, KeyBytes::Bytes(b)) => {
                bytes.extend_from_slice(b);
                None
            }
            (_, KeyBytes::Interrupt) => Some(Typed::Interrupt),
            (_, KeyBytes::EndOfInput) => Some(Typed::EndOfInput),
        };
        let mut all = Vec::new();
        if !bytes.is_empty() || last.is_none() {
            all.push(Typed::Bytes(bytes));
        }
        all.extend(last);
        all
    }

    pub(super) async fn send(&self, cx: &ToolCtx, plan: Plan, guard: &mut Guard<'_>) -> ToolDone {
        let Plan::Write {
            id,
            scope,
            text,
            key,
            terminal,
        } = plan
        else {
            unreachable!("a write call keeps a write plan")
        };
        let backend = &self.kit.backend;
        let mut more: Facts = vec![
            ("process", Value::from(id.as_str())),
            ("terminal", Value::Bool(terminal)),
        ];
        // The process may have asked for a password while the card waited.
        if let Err(e) = self.waiting_on(cx, &id) {
            return fail(e);
        }
        for typed in Self::typed(&text, key, terminal) {
            match backend.write(&cx.session, &id, &typed, Typist::Model).await {
                Ok(()) => {}
                Err(e) if e.code == code::UNKNOWN_PROCESS => return fail(self.unknown(cx, &id)),
                Err(e) => return fail(e),
            }
        }
        let call = cx.call.clone();
        self.kit
            .session(&cx.session, |s| s.waits.insert(id.clone(), call));
        let settled = Wait::Settled {
            quiet_ms: SETTLE_QUIET_MS,
            max_ms: SETTLE_MAX_MS,
        };
        let read = backend.read_within(&cx.session, &id, settled);
        let Some(read) = self.unless_stopped(guard, read).await else {
            self.kit.session(&cx.session, |s| s.waits.remove(&id));
            return ToolDone::cancelled();
        };
        let p = match read {
            Ok(p) => p,
            Err(e) if e.code == code::UNKNOWN_PROCESS => return fail(self.unknown(cx, &id)),
            Err(e) => return fail(e),
        };
        let first = format!("Sent to process {id}.\n{}", self.state_line(cx, &id, &p));
        let output = self.clean_for(cx, &id, p.output.clone(), p.ended.is_some());
        self.kit.session(&cx.session, |s| {
            s.waits.remove(&id);
            s.quiet.remove(&id);
        });
        self.facts(&p, &mut more);
        let reply = Reply {
            first,
            label: "New output:",
            empty: "No new output.",
            output,
            trailers: Vec::new(),
            exit: p.ended.as_ref().and_then(|e| e.code),
        };
        let mut done = ToolDone::ok(self.reply(cx, reply, &mut more).await);
        done.meta = Some(self.meta(cx, &scope, more));
        done
    }
}

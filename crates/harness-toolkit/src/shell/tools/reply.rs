// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A shell result as the model reads it: a first line, what the sandbox
//! refused, the output block cut to the cap, and the trailers; and the
//! facts of its meta.

use super::super::text::{fit_with, fits, Cut};
use super::super::{refused, Enforcement, Output};
use super::{shown, ShellTool};
use harness_core::{Block, Value};
use harness_tools::{ToolCtx, ToolDone};

/// What one result says.
pub(super) struct Reply {
    /// The first line (two for a write).
    pub(super) first: String,
    /// The output block's label, and what an empty block says.
    pub(super) label: &'static str,
    pub(super) empty: &'static str,
    /// The cleaned output.
    pub(super) output: Output,
    /// Lines after the output, in order.
    pub(super) trailers: Vec<String>,
    /// The exit code of a command that ended, to read a refusal from.
    pub(super) exit: Option<i32>,
}

/// The facts of a result's meta, in order.
pub(super) type Facts = Vec<(&'static str, Value)>;

impl ShellTool {
    /// The enforcement and what the backend refused: lines to put after
    /// the first line, closed by the sentence that says what to do.
    pub(super) fn refusals(
        &self,
        cx: &ToolCtx,
        exit: Option<i32>,
        said: &str,
        more: &mut Facts,
    ) -> Vec<String> {
        let backend = &self.kit.backend;
        let level = backend.enforcement();
        // A backend that does not confine says nothing more.
        if level == Enforcement::None {
            return Vec::new();
        }
        more.push(("enforcement", Value::from(level.as_str())));
        let (mut kept, mut total) = refused::keep(backend.refused(&cx.session, &cx.call));
        if kept.is_empty() {
            if let Some(r) = refused::infer(exit, said) {
                (kept, total) = (vec![r], 1);
            }
        }
        if kept.is_empty() {
            return Vec::new();
        }
        let mut lines = refused::lines(&kept, total);
        lines.push(refused::closing(&kept).to_owned());
        more.push(("refused", refused::meta(&kept)));
        more.push(("refused_count", Value::from(total as u64)));
        lines
    }

    /// The facts said once a session: the limits in force, and the
    /// processes a restart ended, as meta and as a trailer.
    fn once(&self, cx: &ToolCtx, trailers: &mut Vec<String>, more: &mut Facts) {
        let (limits, lost) = self.kit.session(&cx.session, |s| {
            let limits = !std::mem::replace(&mut s.limits_said, true);
            let lost = !std::mem::replace(&mut s.lost_said, true);
            (limits, lost.then(|| s.lost.clone()))
        });
        if limits {
            let l = self.kit.backend.limits();
            more.push((
                "limits",
                Value::object([
                    ("life_s", Value::from(l.life_s)),
                    ("silence_s", Value::from(l.silence_s)),
                    ("kept_s", Value::from(l.kept_s)),
                ]),
            ));
        }
        if let Some(lost) = lost.filter(|l| !l.is_empty()) {
            trailers.push(format!(
                "Processes from before the restart are gone: {}.",
                lost.join(", ")
            ));
            let ids = lost.iter().map(|p| Value::from(p.as_str())).collect();
            more.push(("lost", Value::Array(ids)));
        }
    }

    /// The result text: first line, refusals, output block, trailers.
    pub(super) async fn reply(&self, cx: &ToolCtx, mut r: Reply, more: &mut Facts) -> String {
        self.once(cx, &mut r.trailers, more);
        let lines = self.refusals(cx, r.exit, &r.output.text, more);
        let empty = r.output.text.is_empty() && r.output.omitted == 0;
        let mut out = r.first.clone();
        if empty {
            out.push(' ');
            out.push_str(r.empty);
        }
        for l in &lines {
            out.push('\n');
            out.push_str(l);
        }
        if !empty {
            let rest: usize = r.trailers.iter().map(|t| t.len() + 1).sum();
            let used = out.len() + r.label.len() + 2 + rest;
            let room = Self::cap(cx).saturating_sub(used);
            let cut = self.cut(cx, &r.output, room, more).await;
            out.push('\n');
            out.push_str(r.label);
            out.push('\n');
            out.push_str(&fit_with(&r.output, room, &cut));
        }
        for t in &r.trailers {
            if !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(t);
        }
        out
    }

    /// Where the whole output is when it does not fit: kept once, under
    /// the call's id, when the kit has a store.
    async fn cut(&self, cx: &ToolCtx, output: &Output, room: usize, more: &mut Facts) -> Cut {
        let Some(store) = self.kit.results.as_ref().filter(|_| !fits(output, room)) else {
            return Cut::NotKept;
        };
        match store.put(&cx.session, &cx.call, &output.text).await {
            Ok(_) => {
                more.push(("kept", Value::from(cx.call.as_str())));
                Cut::Kept(cx.call.to_string())
            }
            Err(_) => Cut::NotKept,
        }
    }

    /// An error result, with what the sandbox refused after its first
    /// line.
    pub(super) fn failed(&self, cx: &ToolCtx, mut done: ToolDone, more: &mut Facts) -> ToolDone {
        let said = match done.content.first() {
            Some(Block::Text { text }) => text.clone(),
            _ => String::new(),
        };
        let lines = self.refusals(cx, None, &said, more);
        if let Some(Block::Text { text }) = done.content.first_mut() {
            *text = refused::insert(text, &lines);
        }
        done
    }

    /// The result's meta: its scope and backend, the facts, and what the
    /// session has running.
    pub(super) fn meta(&self, cx: &ToolCtx, scope: &str, more: Facts) -> Value {
        let kit = &self.kit;
        let mut facts = vec![
            ("scope", Value::from(scope)),
            ("backend", Value::from(kit.backend.name())),
        ];
        facts.extend(more);
        let all = kit.backend.processes(&cx.session);
        let running = all.iter().filter(|p| p.running).map(|p| {
            Value::object([
                ("process", Value::from(p.id.as_str())),
                ("command", Value::from(shown(&p.command))),
            ])
        });
        facts.push(("processes", Value::Array(running.collect())));
        Value::object(facts)
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A step's request from the view.

use super::numbers::Weigh;
use super::HistoryView;
use crate::history::{hold_memory, outside, request_for, HistoryError};
use crate::model::ModelRequest;
use harness_core::offer::TrimRule;
use harness_core::*;

impl HistoryView {
    /// The request of `step`, whose `step.start` has been applied. Bytes
    /// equal `request_for(events, step)`. A reply step whose start is the
    /// newest event history reads is built from the kept messages; any
    /// other step (a title or summary step, or a reply step with history
    /// events after its start) from the view's own log.
    ///
    /// Fills `hints`. For a reply or summary step it also compares the
    /// request with the last one built (`last_report`); asked again for
    /// the same step, it gives the same hints and report.
    pub fn request(&mut self, step: &StepId) -> Result<ModelRequest, HistoryError> {
        let mut req = self.build(step)?;
        self.hint(step, &mut req);
        Ok(req)
    }

    fn build(&mut self, step: &StepId) -> Result<ModelRequest, HistoryError> {
        let live = self
            .start
            .as_ref()
            .filter(|m| &m.step == step && m.version == self.version);
        let Some(mark) = live else {
            return request_for(&self.log, step);
        };
        let e = &self.log[mark.index];
        let Event::StepStart(ss) = &e.event else {
            return request_for(&self.log, step);
        };
        if ss.purpose != Purpose::Reply {
            return request_for(&self.log, step);
        }
        let messages = self.live.messages();
        // As `request_for`: a prefill only onto a partial reply.
        let on_reply = messages
            .last()
            .is_some_and(|m| m.role == crate::Role::Assistant);
        let mut req = ModelRequest {
            model: ss.model.clone(),
            params: ss.params.clone(),
            system: self.system.clone(),
            messages,
            tools: self.tools().to_vec(),
            prefill: mark.prefill && on_reply,
            privacy: Vec::new(),
            redacted: Vec::new(),
            as_of: e.at,
            hints: Default::default(),
        };
        crate::pictures::place(&mut req.messages, crate::pictures::sees(ss));
        hold_memory(&mut req, ss.memory_policy.as_ref());
        outside::apply(&mut req, self.captured);
        Ok(req)
    }

    /// Twelfths of the request a step with this `start` in `turn` would
    /// send now.
    pub(crate) fn start_twelfths(&self, turn: &TurnId, start: &StepStart) -> u64 {
        if start.purpose != Purpose::Summary {
            return self.reply_twelfths(start);
        }
        let rule = TrimRule {
            over_bytes: u64::MAX,
            head_bytes: 0,
            tail_bytes: 0,
        };
        self.weigh_twelfths(&Weigh {
            turn,
            start,
            rule,
            trims: &[],
            summary: None,
            summary_step: true,
        })
    }
}

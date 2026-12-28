// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kit calls: the resolving state between waiting and the verdict, and the
//! approval a verdict asks for (`docs/kits.md`). A resolve failure is the
//! call's result and never an approval request.

use crate::machine::Session;
use crate::tools::State;
use crate::*;
use harness_core::access::{Access, GrantAnswer, PreviewItem};
use harness_core::policy_codes;
use harness_policy::{breaker, confirm, rememberable, tighten, unattended, Resolved, Verdict};

impl Session {
    /// Ask the host to resolve a kit call.
    pub(crate) fn resolve(&mut self, id: CallId, rec: ToolCall, spec: ToolSpec) {
        if let Some(c) = self.calls_mut().and_then(|c| c.calls.get_mut(&id)) {
            c.state = State::Resolving;
        }
        self.out.push(Output::Resolve { call: rec, spec });
    }

    /// The host resolved a kit call: judge it on its access and grant.
    pub(crate) fn resolved(&mut self, id: CallId, result: Result<(Access, GrantAnswer), ToolDone>) {
        let open = self
            .calls_mut()
            .and_then(|c| c.calls.get(&id))
            .filter(|c| c.state == State::Resolving)
            .map(|c| (c.record.clone(), c.spec.clone()));
        let Some((rec, Some(spec))) = open else {
            self.out.push(Output::Refused(Refusal::NotOpen));
            return;
        };
        let (mut access, grant) = match result {
            Ok(pair) => pair,
            Err(done) => return self.finish(&id, done, false),
        };
        tighten(&mut access, &self.flags);
        let policy = self.cfg.preset.policy.policy.clone();
        let resolved = Resolved {
            access: &access,
            grant: &grant,
        };
        let verdict = policy.judge(&spec, &self.flags, Some(resolved));
        let typed = confirm(Some(resolved)) == Confirm::Typed;
        if let Some(c) = self.calls_mut().and_then(|c| c.calls.get_mut(&id)) {
            c.access = Some(access);
            c.typed = typed;
            c.state = State::Waiting;
        }
        self.judged(id, &rec, &spec, verdict);
    }

    /// The plan mode rule for a call, while the mode is `plan`.
    fn plan_mode_rule(&mut self, id: &CallId, spec: &ToolSpec) -> Option<Verdict> {
        if crate::mode::mode_of(&self.events) != Mode::Plan {
            return None;
        }
        let access = self
            .calls_mut()
            .and_then(|c| c.calls.get(id))?
            .access
            .clone();
        unattended::in_plan_mode(spec, access.as_ref())
    }

    /// Act on a verdict: run, refuse, or ask the person.
    pub(crate) fn judged(&mut self, id: CallId, rec: &ToolCall, spec: &ToolSpec, verdict: Verdict) {
        // Plan mode refuses a change before the usual verdict.
        let verdict = match self.plan_mode_rule(&id, spec) {
            Some(denied) => denied,
            None => verdict,
        };
        let asks = matches!(verdict, Verdict::Ask(_));
        let rule = match unattended::for_class(&self.cfg.preset.class, verdict) {
            Verdict::Allow => return self.run(id),
            // No one to ask, or plan mode: refused, nothing written for
            // the person.
            Verdict::Deny(reason) => {
                let code = unattended::denial_code(&reason)
                    .or(asks.then_some(policy_codes::POLICY_UNATTENDED));
                let done = match code {
                    Some(code) => ToolDone::denied_as(code, &reason),
                    None => ToolDone::denied(&reason),
                };
                return self.finish(&id, done, false);
            }
            Verdict::Ask(rule) => rule,
        };
        // Too many refusals in this turn: not asked again.
        if self.turn.as_ref().is_some_and(|t| t.breaker.blocks()) {
            let (code, text) = (policy_codes::POLICY_BREAKER, breaker::BLOCK_TEXT);
            return self.finish(&id, ToolDone::denied_as(code, text), false);
        }
        // A call to a tool already turned down in this step, on the same
        // scope, is not asked again.
        let before = self.calls_mut().and_then(|c| {
            let key = crate::decide::denial_key(c.calls.get(&id)?);
            c.denied.get(&key).cloned()
        });
        if let Some(reason) = before {
            let said = crate::decide::skipped(&rec.tool, &reason);
            return self.finish(&id, ToolDone::denied(&said), false);
        }
        // The interceptors may only tighten: a deny ends the call, an ask
        // adds its reason to the card.
        let screened = self
            .calls_mut()
            .and_then(|c| c.calls.get(&id))
            .and_then(|c| c.screened.clone());
        let warning = match screened {
            Some(w) => w,
            None => match self.screen(&id, rec) {
                Link::Deny(reason) => {
                    let code = harness_core::policy_codes::INTERCEPTOR_DENIED;
                    return self.finish(&id, ToolDone::denied_as(code, &reason), false);
                }
                Link::Ask(r) => Some(r),
                Link::Pass => None,
            },
        };
        let (access, typed) = self
            .calls_mut()
            .and_then(|c| c.calls.get(&id))
            .map(|c| (c.access.clone(), c.typed))
            .unwrap_or_default();
        let followers = self.batch_followers(&id, spec, &rule);
        let approval = ApprovalId::new(self.next_id("apv"));
        let expires = self.now + self.cfg.preset.policy.approval_timeout_ms;
        let step = self.calls_mut().map(|c| c.step.clone());
        let effects = Access::narrow(access.as_ref(), &spec.effects);
        let remember = access.as_ref().map(|a| rememberable(&rule, Some(a)));
        let (said, calls) = match followers.is_empty() {
            true => (summary(rec), Vec::new()),
            false => {
                let n = followers.len() + 1;
                let calls = std::iter::once(id.clone()).chain(followers).collect();
                (format!("{n} calls to {}", rec.tool), calls)
            }
        };
        let mut preview = access
            .as_ref()
            .map(|a| a.preview.clone())
            .unwrap_or_default();
        preview.extend(warning.map(|w| PreviewItem::warning(&w)));
        preview.extend(crate::guard::finding_warning(&rule, &self.findings));
        let request = ApprovalRequest {
            approval: approval.clone(),
            call: Some(id.clone()),
            summary: said,
            rule,
            effects,
            expires_at: Some(expires),
            scope: access.as_ref().map(|a| a.scope.clone()),
            preview,
            reversible: access.as_ref().map(|a| a.reversible),
            remember,
            confirm: typed.then_some(Confirm::Typed),
            calls: calls.clone(),
        };
        // A card too large to read is never shown: the call ends here.
        if crate::guard::preview_bytes(&request) > crate::guard::PREVIEW_MAX {
            let code = harness_core::policy_codes::APPROVAL_TOO_LARGE;
            let said = "This is too large to show for approval. Do it in smaller parts.";
            return self.finish(&id, ToolDone::error(code, said), false);
        }
        self.emit(step, Event::ApprovalRequest(request));
        let state = State::Approval(approval, Some(expires));
        let ids = if calls.is_empty() { vec![id] } else { calls };
        if let Some(c) = self.calls_mut() {
            for i in &ids {
                if let Some(x) = c.calls.get_mut(i) {
                    x.state = state.clone();
                }
            }
        }
    }
}

/// What the person sees on an approval: the tool and its input, short.
fn summary(rec: &ToolCall) -> String {
    let input = serde_json::to_string(&rec.input).unwrap_or_default();
    let mut s = format!("{} {}", rec.tool, input);
    if s.len() > 200 {
        let mut cut = 197;
        while !s.is_char_boundary(cut) {
            cut -= 1;
        }
        s.truncate(cut);
        s.push('…');
    }
    harness_core::safe::one_line(&s, 200)
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Deny rules in the host (`docs/permissions.md`, step V3): the rule list
//! of a session, the check of a call on what it is about, and the tools a
//! rule forbids outright, which are left out of the offer.

use crate::exec::lock;
use crate::host::{Inner, Slot};
use harness_core::access::{Access, DenyRule, Subjects};
use harness_core::*;
use harness_policy::deny;
use harness_tools::{Handler, Tool, ToolCtx, ToolDone};

impl Inner {
    /// The rules for a session of `app` whose preset has `preset` rules:
    /// the host's, the preset's, then the person's, read now (the person's
    /// can change while a session runs).
    pub(crate) fn deny_rules(&self, app: &AppId, preset: &[DenyRule]) -> Vec<DenyRule> {
        let mut rules = self.cfg.deny.clone();
        rules.extend_from_slice(preset);
        if let Some(g) = &self.deps.grants {
            rules.extend(g.denies(app));
        }
        rules
    }

    /// The refusal of a call a rule forbids: the tool's subjects, and the
    /// scope's id for a site or an app.
    pub(crate) fn denied(
        &self,
        slot: &Slot,
        tool: Option<&dyn Tool>,
        call: &ToolCall,
        ctx: &ToolCtx,
        access: Option<&Access>,
    ) -> Option<ToolDone> {
        let rules = self.deny_rules(&slot.app, &slot.cfg.preset.policy.deny);
        if rules.is_empty() {
            return None;
        }
        let mut subjects = match tool {
            Some(t) => t.subjects(&call.input, ctx),
            None => Subjects::Listed(Vec::new()),
        };
        let named = access.filter(|a| matches!(a.scope.kind, ScopeKind::Site | ScopeKind::App));
        if let (Subjects::Listed(list), Some(a)) = (&mut subjects, named) {
            list.push(a.scope.id.clone());
        }
        let hit = deny::check(&rules, &call.tool, &subjects)?;
        Some(ToolDone::denied_as(hit.code(), &hit.text()))
    }

    /// The refusal of a call to a tool with no scope, checked as it would
    /// run (a kit call was checked when it resolved).
    pub(crate) fn denied_at_run(
        &self,
        slot: &Slot,
        call: &ToolCall,
        spec: &ToolSpec,
    ) -> Option<ToolDone> {
        if spec.scope.is_some() {
            return None;
        }
        let tool = match lock(&slot.registry)
            .get(&spec.name)
            .map(|e| e.handler.clone())
        {
            Some(Handler::Engine(t)) => Some(t),
            _ => None,
        };
        let ctx = self.tool_ctx(slot, call);
        self.denied(slot, tool.as_deref(), call, &ctx, None)
    }

    /// Leave out of an offer the tools a rule forbids outright.
    pub(crate) fn unblocked(&self, app: &AppId, preset: &[DenyRule], specs: &mut Vec<ToolSpec>) {
        let rules = self.deny_rules(app, preset);
        specs.retain(|t| !deny::blocked(&rules, &t.name));
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kit tools in the host (`docs/kits.md`): the three offer filters
//! (capability, grants, budget), resolving a call and its grant check, the
//! second check at run, remembered approvals, and the linked folders on the
//! context record.

use crate::allows::SessionAllow;
use crate::exec::{lock, CatchUnwind};
use crate::host::{Inner, Slot};
use harness_core::access::{grant_effect, Access, GrantAnswer, Scope};
use harness_core::offer::offer;
use harness_core::skills::is_skill_tool;
use harness_core::*;
use harness_loop::Input as LoopInput;
use harness_tools::{Handler, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

fn no_grant(scope: &Scope) -> GrantAnswer {
    GrantAnswer::Deny(format!("No permission covers {}.", scope.label))
}

impl Inner {
    /// The result cap for a session offering `tools`: the capability
    /// table's, when any kit or skill tool is offered.
    pub(crate) fn result_cap(&self, cfg: &harness_loop::Config) -> Option<usize> {
        let capped = |t: &ToolSpec| t.scope.is_some() || is_skill_tool(&t.name);
        if !cfg.tools.iter().any(capped) {
            return None;
        }
        let model = &cfg.preset.model.id;
        let caps = self.deps.model.caps(model);
        offer(cfg.profile.as_ref(), model, caps.tools).result_cap
    }

    /// The tool's act on `scope`, checked with the grants. No grant
    /// covers the person's own skills: a save there always asks, and the
    /// grants are not consulted.
    fn check(&self, slot: &Slot, spec: &ToolSpec, scope: &Scope) -> GrantAnswer {
        // The session itself needs no grant.
        if scope.kind == ScopeKind::Session {
            return GrantAnswer::Allow;
        }
        if scope.kind == ScopeKind::Skills {
            // Asked again at every call: a session opened, or forked, while
            // the app could save keeps the tool, but not the right.
            if !self.deps.scopes.may_save_skills(&slot.app) {
                return GrantAnswer::Deny("This app may not save skills.".into());
            }
            return GrantAnswer::Ask;
        }
        // Memory: the shelf's answer for the session as it is now; the
        // grants are not consulted (the store enforces the shelf).
        if scope.kind == ScopeKind::Memory {
            let (untrusted, class) = match self.recall().and_then(|r| r.session(&slot.id)) {
                Some(m) => (m.untrusted, m.class),
                None => return no_grant(scope),
            };
            return crate::memory_tools::answer(&spec.name, &scope.id, &class, untrusted);
        }
        let effect = grant_effect(spec.scope.as_ref(), &spec.effects);
        // A session's own attachments are read without a grant; no other
        // session reads them.
        if scope.kind == ScopeKind::Folder && scope.id.starts_with("attachments:") {
            let own = scope.id == harness_toolkit::files::attach::folder_id(&slot.id);
            return match own && effect == Some(Effect::ReadsPrivateData) {
                true => GrantAnswer::Allow,
                false => GrantAnswer::Deny("Attachments belong to another chat.".into()),
            };
        }
        // An action in another app always asks: a standing grant that does
        // not ask first is read as one that does, and no session answer is
        // consulted.
        if scope.kind == ScopeKind::App {
            return match (&self.deps.grants, effect) {
                (Some(g), Some(e)) => match g.check(&slot.app, &SessionId::from(""), &e, scope) {
                    GrantAnswer::Allow => GrantAnswer::Ask,
                    answer => answer,
                },
                _ => no_grant(scope),
            };
        }
        match (&self.deps.grants, effect) {
            (Some(g), Some(e)) => {
                // The standing grants alone: no session has the empty id.
                match g.check(&slot.app, &SessionId::from(""), &e, scope) {
                    // Asks first: allowed only by this session's answer
                    // for this very tool, while the grants still hold the
                    // answer (revoking the grant drops it there).
                    GrantAnswer::Ask => {
                        let held = g.check(&slot.app, &slot.id, &e, scope);
                        let allow = SessionAllow::new(&slot.id, &spec.name, &e, scope);
                        match held {
                            GrantAnswer::Allow if self.allowed_for_session(&allow) => held,
                            GrantAnswer::Allow => GrantAnswer::Ask,
                            // The grants hold no answer for the session: any
                            // the host kept is from before a revoke.
                            other => {
                                self.forget_for_session(&allow);
                                match other {
                                    GrantAnswer::Deny(r) => GrantAnswer::Deny(r),
                                    _ => GrantAnswer::Ask,
                                }
                            }
                        }
                    }
                    answer => answer,
                }
            }
            _ => no_grant(scope),
        }
    }

    /// The grant answer for an access: its scope's, or, when no grant
    /// covers that and the access names other scopes that would do, the
    /// first of those a grant covers without asking, then the first that
    /// asks. The scope the call is judged on becomes the access's scope.
    pub(crate) fn covered(&self, slot: &Slot, spec: &ToolSpec, access: &mut Access) -> GrantAnswer {
        let first = self.check(slot, spec, &access.scope);
        if matches!(first, GrantAnswer::Allow) || access.also.is_empty() {
            return first;
        }
        let answers: Vec<GrantAnswer> = access
            .also
            .iter()
            .map(|x| self.check(slot, spec, x))
            .collect();
        let find = |want: fn(&GrantAnswer) -> bool| answers.iter().position(want);
        let pick = find(|a| matches!(a, GrantAnswer::Allow)).or_else(|| match first {
            GrantAnswer::Ask => None,
            _ => find(|a| matches!(a, GrantAnswer::Ask)),
        });
        match pick {
            Some(i) => {
                let scope = access.also.swap_remove(i);
                let was = std::mem::replace(&mut access.scope, scope);
                access.also.push(was);
                answers.into_iter().nth(i).unwrap_or(first)
            }
            None => first,
        }
    }

    /// Resolve a kit call: the tool's access, then the grant check, back to
    /// the loop. A failure is the call's result.
    pub(crate) fn resolve_call(self: &Arc<Self>, slot: &Arc<Slot>, call: ToolCall, spec: ToolSpec) {
        let tool = match lock(&slot.registry)
            .get(&spec.name)
            .map(|e| e.handler.clone())
        {
            Some(Handler::Engine(t)) => t,
            _ => {
                let msg = format!("{} cannot run here.", spec.name);
                let result = Err(ToolDone::error("kit.unavailable", &msg));
                self.feed(
                    slot,
                    LoopInput::Resolved {
                        call: call.call,
                        result,
                    },
                );
                return;
            }
        };
        let ctx = self.tool_ctx(slot, &call);
        let (me, s) = (self.clone(), slot.clone());
        let task = async move {
            let resolved = match tool.access(&call.input, &ctx) {
                None => None,
                // A purge stops the resolve as it stops a run.
                Some(f) => match s.tools.work(CatchUnwind(Box::pin(f))).await {
                    Some(out) => out.ok(),
                    None => return,
                },
            };
            let result = match resolved {
                None => {
                    let msg = format!("{} could not work out what it would touch.", spec.name);
                    Err(ToolDone::error("kit.no_access", &msg))
                }
                Some(Err(done)) => Err(done),
                Some(Ok(access))
                    if std::iter::once(&access.scope)
                        .chain(&access.also)
                        .any(|x| Some(&x.kind) != spec.scope.as_ref()) =>
                {
                    let msg = format!("{} resolved to the wrong kind of scope.", spec.name);
                    Err(ToolDone::error("kit.scope", &msg))
                }
                // A deny rule refuses before the grant check, and is never
                // asked.
                Some(Ok(mut access)) => {
                    match me.denied(&s, Some(tool.as_ref()), &call, &ctx, Some(&access)) {
                        Some(done) => Err(done),
                        None => {
                            let grant = me.covered(&s, &spec, &mut access);
                            // A denied call never runs, so its scope is not kept.
                            if !matches!(grant, GrantAnswer::Deny(_)) {
                                lock(&s.scopes).insert(call.call.clone(), access.scope.clone());
                            }
                            Ok((access, grant))
                        }
                    }
                }
            };
            let input = LoopInput::Resolved {
                call: call.call.clone(),
                result,
            };
            me.apply(&s, input).await;
        };
        let h = self.deps.executor.run(slot.id.clone(), Box::pin(task));
        self.hold(h);
    }

    /// The check again, as the call runs: a grant revoked since the verdict
    /// refuses it. Only a denial refuses: a grant switched to "ask first"
    /// after the verdict does not ask again, because the verdict already
    /// allowed the call or the person already answered it.
    pub(crate) fn recheck(&self, slot: &Slot, call: &CallId, spec: &ToolSpec) -> Option<ToolDone> {
        spec.scope.as_ref()?;
        let Some(scope) = lock(&slot.scopes).remove(call) else {
            let msg = format!("{} was not resolved before it ran.", spec.name);
            return Some(ToolDone::error("kit.unresolved", &msg));
        };
        match self.check(slot, spec, &scope) {
            GrantAnswer::Deny(reason) => Some(ToolDone::error("grant.revoked", &reason)),
            _ => None,
        }
    }

    /// What an engine tool knows about the call it serves, with the turn
    /// its `tool.call` was recorded in.
    pub(crate) fn tool_ctx(&self, slot: &Slot, call: &ToolCall) -> ToolCtx {
        let (turn, approved) = {
            let lp = lock(&slot.lp);
            let events = lp.events();
            let turn = crate::allows::turn_of(events, &call.call);
            if let Some(recall) = self.recall() {
                let failed = crate::recall::failed_saves(events, turn.as_ref());
                let model = crate::allows::model_of(events, &call.call);
                recall.set_state(&slot.id, lp.flags().untrusted, failed, model);
            }
            (turn, crate::allows::approved(events, &call.call))
        };
        ToolCtx {
            session: slot.id.clone(),
            app: slot.app.clone(),
            call: call.call.clone(),
            now: self.now(),
            child: call.child.clone(),
            result_cap: slot.result_cap,
            turn,
            asker: None,
            approved,
        }
    }

    /// A person allowed `request` for longer than once, with a verified
    /// token: the grants keep it for the act and the place. For the
    /// session, the host also keeps which tool it was for, and the answer
    /// covers that tool only.
    pub(crate) fn remember(
        &self,
        session: &SessionId,
        owner: &AppId,
        request: &ApprovalRequest,
        how: &Remember,
    ) {
        let (Some(g), Some(scope)) = (&self.deps.grants, &request.scope) else {
            return;
        };
        // A save to the person's skills is never remembered.
        if scope.kind == ScopeKind::Skills {
            return;
        }
        let Some(effect) = grant_effect(Some(&scope.kind), &request.effects) else {
            return;
        };
        if *how != Remember::Session {
            g.remember(owner, session, &effect, scope, how);
            self.audit_remember(session, owner, request, &effect, how);
            return;
        }
        // A session answer stands for a grant that asks first. One given
        // while no such grant is there (revoked while the approval was
        // open) is not kept, so issuing the grant again asks again.
        let standing = g.check(owner, &SessionId::from(""), &effect, scope);
        if standing != GrantAnswer::Ask {
            return;
        }
        g.remember(owner, session, &effect, scope, how);
        self.audit_remember(session, owner, request, &effect, how);
        let slot = lock(&self.state).sessions.get(session).cloned();
        let tool = slot.and_then(|s| {
            let call = request.call.as_ref()?;
            crate::allows::tool_of(lock(&s.lp).events(), call)
        });
        if let Some(tool) = tool {
            self.allow_for_session(SessionAllow::new(session, &tool, &effect, scope));
        }
    }

    /// The linked folders' names, for the context record, when the session
    /// offers a folder tool.
    pub(crate) fn folders(&self, slot: &Slot) -> Vec<String> {
        let folder_tool = slot
            .cfg
            .tools
            .iter()
            .any(|t| t.scope == Some(ScopeKind::Folder));
        let Some(g) = self.deps.grants.as_ref().filter(|_| folder_tool) else {
            return Vec::new();
        };
        let mut names: Vec<String> = Vec::new();
        for h in g.held(&slot.app, &slot.id) {
            if h.scope.kind == ScopeKind::Folder && !names.contains(&h.scope.label) {
                names.push(h.scope.label);
            }
        }
        names
    }

    /// Purged sessions take their remembered approvals, and what they
    /// could load, with them.
    pub(crate) fn forget_sessions(&self, sessions: &[SessionId]) {
        if let Some(g) = &self.deps.grants {
            g.forget(sessions);
        }
        self.drop_in_kits(sessions);
        if let Some(screen) = &self.screen {
            screen.forget(sessions);
        }
    }
}

/// A refusal at run, as the call's output.
pub(crate) fn refused(done: ToolDone) -> ToolOutput {
    ToolOutput::Done(done)
}

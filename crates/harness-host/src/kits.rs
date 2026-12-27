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
use harness_core::offer::{admit_split, offer, Admitted, KitCandidate};
use harness_core::skills::is_skill_tool;
use harness_core::*;
use harness_loop::Input as LoopInput;
use harness_tools::{Handler, Registry, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

fn no_grant(scope: &Scope) -> GrantAnswer {
    GrantAnswer::Deny(format!("No permission covers {}.", scope.label))
}

impl Inner {
    /// The kit tools a new session of `app` is offered, by name, and the
    /// ones that passed every filter but the count (findable): the
    /// preset's kits, kept to what the app's grants could cover and the
    /// capability table's budget. Interactive sessions only: host backends
    /// are not confined.
    pub(crate) fn kit_tools(
        &self,
        preset: &harness_preset::Preset,
        app: &AppId,
        session: &SessionId,
        profile: Option<&Profile>,
        model: Option<&str>,
    ) -> Admitted {
        let Some(grants) = &self.deps.grants else {
            return Admitted::default();
        };
        if preset.kits.is_empty() || preset.class != SessionClass::Interactive {
            return Admitted::default();
        }
        let model = model.unwrap_or(&preset.model.id);
        let budget = offer(profile, model, self.deps.model.caps(model).tools).kit_tools;
        if budget == 0 {
            return Admitted::default();
        }
        let engine = self.engine_tools(app, session, &preset.class);
        let tools: Vec<_> = engine
            .iter()
            .filter(|t| t.offered(app))
            .filter_map(|t| t.kit().map(|k| (t.spec(), k)))
            .collect();
        let candidates: Vec<KitCandidate<'_>> = tools
            .iter()
            .map(|(spec, k)| KitCandidate {
                spec,
                kit: k.kit,
                core: k.core,
            })
            .collect();
        let mut got = admit_split(
            &preset.kits,
            &candidates,
            &grants.held(app, session),
            budget,
        );
        // Reading and stopping a process is of no use to a session that
        // cannot start one: without `run_command` offered, no other shell
        // tool is offered or findable.
        let shell = |n: &String| harness_core::kits::kit_spec(n).is_some_and(|k| k.kit == "shell");
        if !got.offered.iter().any(|n| n == "run_command") {
            got.offered.retain(|n| !shell(n));
            got.left_out.retain(|n| n == "run_command" || !shell(n));
        }
        got
    }

    /// The engine tools a session of `app` may call: the preset's
    /// allow-list, and the kit and skill tools admitted for it (`named`).
    pub(crate) fn registry_for(
        &self,
        preset: &harness_preset::Preset,
        (app, session): (&AppId, &SessionId),
        named: &[String],
    ) -> Registry {
        let mut r = Registry::new();
        for t in &self.engine_tools(app, session, &preset.class) {
            let name = t.spec().name;
            // A kit tool comes in only through the offer filters and a
            // skill tool only with a catalog, never by being named in
            // `tools.allow`.
            let free =
                t.kit().is_none() && !is_skill_tool(&name) && !crate::recall::is_memory_tool(&name);
            let allowed = free && preset.tools.allow.contains(&name);
            if (allowed || named.contains(&name)) && t.offered(app) {
                r.add_engine(t.clone());
            }
        }
        r
    }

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
        if scope.kind == ScopeKind::Skills {
            // Asked again at every call: a session opened, or forked, while
            // the app could save keeps the tool, but not the right.
            if !self.deps.scopes.may_save_skills(&slot.app) {
                return GrantAnswer::Deny("This app may not save skills.".into());
            }
            return GrantAnswer::Ask;
        }
        let effect = grant_effect(spec.scope.as_ref(), &spec.effects);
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
                Some(Ok(mut access)) => {
                    let grant = me.covered(&s, &spec, &mut access);
                    // A denied call never runs, so its scope is not kept.
                    if !matches!(grant, GrantAnswer::Deny(_)) {
                        lock(&s.scopes).insert(call.call.clone(), access.scope.clone());
                    }
                    Ok((access, grant))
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

    /// What an engine tool knows about the call it serves.
    pub(crate) fn tool_ctx(&self, slot: &Slot, call: &ToolCall) -> ToolCtx {
        ToolCtx {
            session: slot.id.clone(),
            app: slot.app.clone(),
            call: call.call.clone(),
            now: self.now(),
            child: call.child.clone(),
            result_cap: slot.result_cap,
            turn: None,
            asker: None,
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
    }
}

/// A refusal at run, as the call's output.
pub(crate) fn refused(done: ToolDone) -> ToolOutput {
    ToolOutput::Done(done)
}

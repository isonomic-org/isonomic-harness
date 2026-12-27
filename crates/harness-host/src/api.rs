// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Driving sessions: send, continue, cancel, approvals, questions, client
//! tools and subscriptions (`docs/host-api.md`). Purge is in `purge`.

use crate::events::Subscription;
use crate::exec::lock;
use crate::host::Host;
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_loop::Input as LoopInput;
use harness_policy::{interpret, may_answer, may_decide, DecideError, PendingApproval};

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

use crate::sessions::refused;

/// Refuse input of more than [`MESSAGE_MAX`] bytes as JSON: the
/// event that carries it could not be written to the log.
fn too_long(what: &str, bytes: usize) -> Result<(), HostError> {
    if bytes <= MESSAGE_MAX {
        return Ok(());
    }
    Err(HostError::InvalidInput(format!(
        "The {what} takes {bytes} bytes, more than the {MESSAGE_MAX} allowed."
    )))
}

impl Host {
    /// Send input; a turn opens when it is claimed. Content over
    /// [`MESSAGE_MAX`] as JSON is `InvalidInput`.
    pub fn send(&self, caller: &Caller, id: &SessionId, input: Input) -> Fut<'_, Accepted> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            // A message with nothing in it opens no turn.
            let said = input.content.iter().any(|b| match b {
                Block::Text { text } => !text.trim().is_empty(),
                Block::Attachment(_) | Block::Mention { .. } => true,
                _ => false,
            });
            if !said {
                return Err(HostError::InvalidInput("The message is empty.".into()));
            }
            too_long("message", harness_log::json_len(&input.content))?;
            let slot = me.owned(&caller, &id).await?;
            for b in &input.content {
                if let Block::Attachment(a) = b {
                    // Its owner only: the bytes are not read here.
                    let blob = me
                        .deps
                        .blobs
                        .meta(&a.blob)
                        .await
                        .map_err(|_| HostError::NotFound)?;
                    if blob.owner != slot.app {
                        return Err(HostError::NotFound);
                    }
                }
            }
            // A component action is the person's: one shown call, an
            // action its spec lists, and a token for it, checked last. The
            // component is frozen from here, before the loop records it,
            // and thawed if the loop refuses it. Of two sent at once, the
            // first to be marked is taken.
            let mut acting = None;
            if let Some(a) = crate::actions::check_action(&slot, &input.content)? {
                let key = (id.clone(), a.call.clone());
                let target = crate::user_actions::Target::Action(a.call);
                let verified = (input.user_action.as_ref())
                    .is_some_and(|t| (me.deps.scopes).verify_action(&caller, t, &id, &target));
                if !verified || !lock(&me.state).acted.insert(key.clone()) {
                    return Err(HostError::MissingUserAction);
                }
                acting = Some(key);
            }
            let queued = lock(&slot.lp).running();
            let context = me
                .deps
                .locale
                .context(&slot.app, &id, me.now(), slot.location_opt_in);
            let context = RequestContext {
                folders: me.folders(&slot),
                ..context
            };
            let memory = me.place_memory(&slot).await;
            me.refresh_offer(&slot).await;
            let outs = me
                .apply(
                    &slot,
                    LoopInput::User {
                        memory,
                        content: input.content,
                        context: Some(context),
                    },
                )
                .await;
            match refused(&outs) {
                Some(e) => {
                    // Not taken, so not frozen: the log shows no action.
                    if let Some(key) = acting {
                        lock(&me.state).acted.remove(&key);
                    }
                    Err(e)
                }
                None => Ok(Accepted { queued }),
            }
        })
    }

    /// Continue the last sealed partial reply.
    pub fn continue_reply(&self, caller: &Caller, id: &SessionId) -> Fut<'_, ()> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            let slot = me.owned(&caller, &id).await?;
            if !me.deps.model.caps(&slot.cfg.preset.model.id).prefill {
                return Err(HostError::ContinueRefused(
                    "The model cannot continue a reply.".into(),
                ));
            }
            let outs = me.apply(&slot, LoopInput::Continue).await;
            match refused(&outs) {
                Some(HostError::Busy) => {
                    Err(HostError::ContinueRefused("A turn is running.".into()))
                }
                Some(e) => Err(e),
                None => Ok(()),
            }
        })
    }

    /// Stop the running turn. Idempotent.
    pub fn cancel(&self, caller: &Caller, id: &SessionId) -> Fut<'_, ()> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            let slot = me.load(&caller, &id).await?;
            me.apply(&slot, LoopInput::Cancel).await;
            Ok(())
        })
    }

    /// Pending approvals the caller may see.
    pub fn list_approvals(&self, caller: &Caller) -> Fut<'_, Vec<PendingApproval>> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move { Ok(lock(&me.state).approvals.list(caller.scope.app())) })
    }

    /// Decide an approval of a session. Approval ids are minted per
    /// session, so the session names which one. Needs a verified
    /// user-action token; Views and third-party code never decide; an
    /// ambiguous answer is a denial.
    pub fn decide_approval(
        &self,
        caller: &Caller,
        session: &SessionId,
        id: &ApprovalId,
        decision: DecisionInput,
        remember: Option<Remember>,
        token: Option<UserActionToken>,
    ) -> Fut<'_, ()> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        let session = session.clone();
        Box::pin(async move {
            if let DecisionInput::Text(raw) = &decision {
                too_long("answer", harness_log::json_len(raw))?;
            }
            let pending = {
                let st = lock(&me.state);
                match st.approvals.get(&session, &id) {
                    Some(p) => p.clone(),
                    None => {
                        let seen = st.decided.contains(&(session.clone(), id))
                            && st
                                .sessions
                                .get(&session)
                                .is_some_and(|s| caller.scope.sees(&s.app));
                        return Err(if seen {
                            HostError::AlreadyDecided
                        } else {
                            HostError::NotFound
                        });
                    }
                }
            };
            // The token is checked only for a pending approval the caller
            // may decide, so a refused call never spends one.
            may_answer(&caller.scope, &pending.owner).map_err(decide_error)?;
            let verified = token
                .as_ref()
                .is_some_and(|t| me.deps.scopes.verify_user_action(&caller, t, &session, &id));
            may_decide(&caller.scope, &pending.owner, token.as_ref(), verified)
                .map_err(decide_error)?;
            let slot = me.slot(&pending.session).ok_or(HostError::NotFound)?;
            let (decision, basis, answer) = interpret(&decision);
            let limit = pending.request.remember.clone().unwrap_or(Remember::Once);
            let remember = remember
                .map(|r| r.at_most(&limit))
                .filter(|r| verified && decision == Decision::Allow && r.rank() > 0);
            let d = ApprovalDecision {
                remember: remember.clone(),
                approval: id,
                decision,
                basis,
                by: caller.decider(),
                answer,
                reason: None,
            };
            let outs = me.apply(&slot, LoopInput::Decision(d)).await;
            // Another decision got there first, or the session failed:
            // this one was not taken, and its caller is told.
            not_taken(&outs, HostError::AlreadyDecided)?;
            // Remembered only once the loop took the decision.
            if let Some(how) = &remember {
                me.remember(&pending.session, &pending.owner, &pending.request, how);
            }
            Ok(())
        })
    }

    /// Answer an ask-user question of a session. The shell or the owning
    /// app may answer; Views and third-party code never do
    /// (`NotAllowedToDecide`), as for approvals: a question in a session a
    /// third-party app owns is answered by the shell only. An answer over
    /// [`MESSAGE_MAX`] as JSON is `InvalidInput`. Needs a verified
    /// user-action token for this question (`MissingUserAction` without
    /// one), checked last, so a refused call spends none.
    pub fn answer_question(
        &self,
        caller: &Caller,
        session: &SessionId,
        id: &QuestionId,
        answer: AnswerInput,
        token: Option<UserActionToken>,
    ) -> Fut<'_, ()> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        let session = session.clone();
        Box::pin(async move {
            let slot = me.load(&caller, &session).await?;
            let key = (session.clone(), id.clone());
            if !lock(&me.state).questions.contains(&key) {
                return Err(HostError::NotFound);
            }
            may_answer(&caller.scope, &slot.app).map_err(decide_error)?;
            let bytes = harness_log::json_len(&(&answer.selected, &answer.text));
            too_long("answer", bytes)?;
            let verified = token
                .as_ref()
                .is_some_and(|t| (me.deps.scopes).verify_answer_action(&caller, t, &session, &id));
            if !verified {
                return Err(HostError::MissingUserAction);
            }
            let a = Answer {
                question: id,
                selected: answer.selected,
                text: answer.text,
                skipped: answer.skipped,
                by: caller.decider(),
            };
            let outs = me.apply(&slot, LoopInput::Answer(a)).await;
            // Answered or closed meanwhile: this answer was not taken.
            not_taken(&outs, HostError::NotFound)
        })
    }

    /// Register the owner app's client tools for a session. The tools of
    /// an app that is not first-party are registered with the effect
    /// `ingests_untrusted_content`, so their results set the session's
    /// untrusted flag.
    pub fn register_client_tools(
        &self,
        caller: &Caller,
        id: &SessionId,
        specs: Vec<ToolSpec>,
    ) -> Fut<'_, ()> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            let slot = me.owned(&caller, &id).await?;
            if let Some(name) = crate::web::kept_name(&specs) {
                let kept = format!("{name} is kept for computer control.");
                return Err(HostError::InvalidTools(kept));
            }
            // What a tool of an app that is not first-party returns is not
            // the person's or Isonomic's: it counts as untrusted content,
            // whatever effects the app declared.
            let first_party = matches!(
                &caller.scope,
                Scope::App {
                    kind: AppKind::FirstParty,
                    ..
                }
            );
            let specs = specs.into_iter().map(|mut s| {
                let untrusted = Effect::IngestsUntrustedContent;
                if !first_party && !s.effects.contains(&untrusted) {
                    s.effects.push(untrusted);
                }
                s
            });
            let specs: Vec<ToolSpec> = specs.collect();
            // The specs, as kept, go into every step's `step.start`.
            let bytes = harness_log::json_len(&specs);
            if bytes > MESSAGE_MAX {
                return Err(HostError::InvalidTools(format!(
                    "The tool list takes {bytes} bytes as JSON, more than the {MESSAGE_MAX} allowed."
                )));
            }
            let specs = {
                let mut r = lock(&slot.registry);
                r.register_client(&slot.app, specs)
                    .map_err(|e| HostError::InvalidTools(format!("{e:?}")))?;
                let mut s = r.specs();
                if !slot.cfg.preset.tools.client {
                    s.retain(|t| t.kind != ToolKind::Client);
                }
                s
            };
            me.apply(&slot, LoopInput::Tools(specs)).await;
            Ok(())
        })
    }

    /// A client tool's result for a call of a session, from the app that
    /// registered the tool. A result for a call that is no longer open, or
    /// not recorded yet, is dropped and audited, with no token asked for. A display call is the host's to answer, so a
    /// result for one is `NotFound`. An ask call's answer that carries
    /// values is the person's: it needs a user-action token minted for
    /// that call (`MissingUserAction` without one, and the call stays
    /// open); `{"answered": false, ...}`, an error and any other tool's
    /// result need none.
    pub fn client_tool_result(
        &self,
        caller: &Caller,
        session: &SessionId,
        call: &CallId,
        outcome: ClientOutcome,
        token: Option<UserActionToken>,
    ) -> Fut<'_, ()> {
        let (me, caller, call) = (self.0.clone(), caller.clone(), call.clone());
        let session = session.clone();
        Box::pin(async move {
            // The content is cut to the result cap; an error's text is not.
            if let ClientOutcome::Error(err, _) = &outcome {
                too_long("error", harness_log::json_len(err))?;
            }
            let slot = me.owned(&caller, &session).await?;
            // One read of the log decides all: with two, the call could be
            // recorded between them and its answer taken with no token.
            let seen = crate::actions::logged(&slot, &call);
            if seen.kind == Some(ToolKind::Display) {
                return Err(HostError::NotFound);
            }
            let open = seen.open;
            if open && seen.ask && crate::actions::carries_values(&outcome) {
                let target = crate::user_actions::Target::Result(call.clone());
                let verified = token
                    .as_ref()
                    .is_some_and(|t| (me.deps.scopes).verify_action(&caller, t, &session, &target));
                if !verified {
                    return Err(HostError::MissingUserAction);
                }
            }
            let held = {
                let mut st = lock(&me.state);
                let key = (session.clone(), call.clone());
                let (held, dropped) = if !open {
                    (false, Some("A result after the call closed was dropped."))
                } else if st.client_calls.contains(&key) {
                    (false, None)
                } else if crate::early::hold(&mut st, &session, &call, &outcome) {
                    // Logged but not dispatched yet: held until it is.
                    (true, None)
                } else {
                    let over = "A result over the number held for the session was dropped.";
                    (false, Some(over))
                };
                if let Some(detail) = dropped {
                    st.audit.push(AuditRecord {
                        session: slot.id.clone(),
                        app: slot.app.clone(),
                        seq: 0,
                        at: me.now(),
                        kind: "tool.result.late".into(),
                        call: Some(call),
                        detail: detail.into(),
                    });
                    return Ok(());
                }
                held
            };
            if held {
                // The call may have closed between the look at the log and
                // the hold: then nothing will take it, so it goes.
                if !crate::early::logged_open(&slot, &call) {
                    lock(&me.state).early.remove(&(session, call));
                }
                return Ok(());
            }
            let output = crate::early::done(outcome);
            me.apply(&slot, LoopInput::Tool { call, output }).await;
            Ok(())
        })
    }

    /// Subscribe to a session's events from `from_seq` (exclusive).
    pub fn subscribe(
        &self,
        caller: &Caller,
        id: &SessionId,
        from_seq: Seq,
    ) -> Fut<'_, Subscription> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            let slot = me.load(&caller, &id).await?;
            let feed = slot.hub.join(me.cfg.subscriber_queue);
            Ok(Subscription::new(me.deps.store.clone(), id, from_seq, feed))
        })
    }
}

/// The answer for an input the loop did not take: the session failed, or
/// what the input was for is no longer open (`gone`).
fn not_taken(outs: &[harness_loop::Output], gone: HostError) -> Result<(), HostError> {
    use harness_loop::{Output, Refusal};
    let refusal = outs.iter().find_map(|o| match o {
        Output::Refused(r) => Some(r),
        _ => None,
    });
    match refusal {
        None => Ok(()),
        Some(Refusal::SessionFailed) => Err(HostError::SessionFailed),
        Some(_) => Err(gone),
    }
}

fn decide_error(e: DecideError) -> HostError {
    match e {
        DecideError::NotFound => HostError::NotFound,
        DecideError::NotAllowedToDecide => HostError::NotAllowedToDecide,
        DecideError::MissingUserAction => HostError::MissingUserAction,
    }
}

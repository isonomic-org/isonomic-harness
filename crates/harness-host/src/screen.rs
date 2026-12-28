// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screen in a turn's context (`docs/kits-senses.md`): whether a turn
//! gets a glance, the glance within its deadline, the part or the line of
//! a failed glance, and the glance the quick-ask panel holds. Everything
//! read here is outside content: it goes to the loop as a prepared part
//! and is never logged, audited or kept beyond what the rules allow.

use crate::exec::lock;
use crate::host::{Host, Inner, Slot};
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::screen::ScreenMode;
use harness_core::senses::errors::{SENSES_NOT_PERMITTED, SENSES_UNAVAILABLE};
use harness_core::*;
use harness_senses::screen::{ComputerKit, Desktop};
use harness_senses::watch::glance::{GLANCE_DEADLINE_MS, HELD_MS};
use harness_senses::watch::{
    decide, note_for, prepare, screen_cap, Ask, Decision, Glance, GlanceAsk, GlanceFailure, TIMEOUT,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// A prepared glance and when the host took it.
struct Held {
    glance: Glance,
    redacted: u32,
    at: Millis,
}

/// A screen watch of the host's own.
pub(crate) struct Watch {
    /// Its capture.
    pub(crate) capture: CaptureId,
    /// How often the screen grant had been revoked when it started: a
    /// later revoke ends it, though the grant stands again.
    pub(crate) revoked: u64,
}

/// The screen the host glances at and watches.
pub(crate) struct Screen {
    pub(crate) desktop: Arc<dyn Desktop>,
    /// One prepared glance per session, for its next flagged input.
    held: Mutex<BTreeMap<SessionId, Held>>,
    /// The sessions with a desktop call of the host's in flight, and who
    /// waits for one to end: the host's calls for a session are serial.
    busy: Mutex<(BTreeSet<SessionId>, Vec<Waker>)>,
    /// The running screen watch of each session.
    pub(crate) watches: Mutex<BTreeMap<SessionId, Watch>>,
    /// The sessions whose watch the desktop would not stop: asked again
    /// at each watchdog tick.
    pub(crate) orphans: Mutex<BTreeSet<SessionId>>,
    /// The engine gave it apart from the computer kit, which forgets for
    /// its own desktop: the host asks it to forget a purged session.
    pub(crate) apart: bool,
}

/// A desktop call of the host's for one session; the next may start once
/// it is dropped.
pub(crate) struct Turn<'a> {
    screen: &'a Screen,
    id: SessionId,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let mut busy = lock(&self.screen.busy);
        busy.0.remove(&self.id);
        for w in std::mem::take(&mut busy.1) {
            w.wake();
        }
    }
}

impl Screen {
    /// The engine's desktop, or the computer kit's.
    pub(crate) fn find(
        desktop: Option<&Arc<dyn Desktop>>,
        kits: &[Arc<dyn harness_tools::Kit>],
    ) -> Option<Arc<Self>> {
        let kit = || {
            kits.iter()
                .find_map(|k| k.as_any()?.downcast_ref::<ComputerKit>())
                .map(|k| k.desktop().clone())
        };
        let apart = desktop.is_some();
        let desktop = desktop.cloned().or_else(kit)?;
        Some(Arc::new(Screen {
            apart,
            desktop,
            held: Mutex::default(),
            busy: Mutex::default(),
            watches: Mutex::default(),
            orphans: Mutex::default(),
        }))
    }

    /// Wait until no other call of the host's for `id` is in flight.
    pub(crate) async fn turn(&self, id: &SessionId) -> Turn<'_> {
        std::future::poll_fn(|cx| {
            let mut busy = lock(&self.busy);
            if busy.0.insert(id.clone()) {
                return Poll::Ready(());
            }
            busy.1.push(cx.waker().clone());
            Poll::Pending
        })
        .await;
        Turn {
            screen: self,
            id: id.clone(),
        }
    }

    /// Drop what is kept for these sessions: the held glance.
    pub(crate) fn forget(&self, ids: &[SessionId]) {
        lock(&self.held).retain(|id, _| !ids.contains(id));
    }

    /// Drop the held glances older than 120 s, used or not.
    pub(crate) fn expire(&self, now: Millis) {
        lock(&self.held).retain(|_, h| now.saturating_sub(h.at) <= HELD_MS);
    }
}

/// The computer kit's `screen_read {ago}` reads only the host's own
/// watches.
pub(crate) fn gate_recall(inner: &Arc<Inner>) {
    let kit = inner
        .kits
        .iter()
        .find_map(|k| k.as_any()?.downcast_ref::<ComputerKit>());
    if let (Some(kit), Some(_)) = (kit, &inner.screen) {
        kit.gate_recall(Arc::new(crate::captures::Gate(Arc::downgrade(inner))));
    }
}

/// The caller is the session's owner: the shell, or the session's own app
/// when it is first party.
pub(crate) fn owner(caller: &Caller, slot: &Slot) -> bool {
    match &caller.scope {
        Scope::Shell => true,
        Scope::App { app, kind } => *kind == AppKind::FirstParty && *app == slot.app,
    }
}

/// A sense's refusal, as the host answers it.
pub(crate) fn sense(e: harness_senses::SenseError) -> HostError {
    HostError::Sense(e.code.into(), e.message)
}

/// The answer when there is no desktop.
pub(crate) fn no_desktop() -> HostError {
    let why = "The screen is not available.".to_owned();
    HostError::Sense(SENSES_UNAVAILABLE.into(), why)
}

impl Inner {
    fn screen_ask<'a>(&self, caller: &Caller, slot: &'a Slot, flagged: bool) -> Ask<'a> {
        Ask {
            mode: slot.cfg.preset.context.screen,
            class: &slot.cfg.preset.class,
            owner: owner(caller, slot),
            granted: crate::captures::granted(self, slot, &ScopeKind::Screen, "apps"),
            desktop: self.screen.is_some(),
            flagged,
            watching: !flagged,
        }
    }

    /// The profile the session's caps follow.
    fn screen_profile(&self, slot: &Slot) -> Profile {
        let profile = slot.cfg.profile.clone().or_else(|| self.profile());
        profile.unwrap_or(Profile::Standard)
    }

    /// Add the screen to a turn's context, when the input asked for it or
    /// a watch runs in watch mode and every condition holds. With the mode
    /// off and no flag, nothing is asked of the desktop.
    pub(crate) async fn screen_for_send(
        self: &Arc<Self>,
        caller: &Caller,
        slot: &Arc<Slot>,
        flagged: bool,
        context: &mut RequestContext,
    ) {
        self.watch_granted(slot).await;
        if !flagged && slot.cfg.preset.context.screen != ScreenMode::Watch {
            return;
        }
        let ask = self.screen_ask(caller, slot, flagged);
        let mut decision = decide(&ask);
        if matches!(decision, Decision::Glance { .. })
            && !flagged
            && !self.own_watch_runs(slot).await
        {
            decision = Decision::None;
        }
        let (Decision::Glance { flash }, Some(screen)) = (decision, &self.screen) else {
            if let Decision::Skipped(why) = decision {
                context.screen_skipped = Some(why.into());
            }
            return;
        };
        let profile = self.screen_profile(slot);
        let held = flagged
            .then(|| self.held_glance(screen, &slot.id))
            .flatten();
        let taken = match held {
            Some(h) => Ok((h.glance, h.redacted)),
            None => {
                let mut ask = match flagged {
                    true => GlanceAsk::on_ask(&profile),
                    false => GlanceAsk::in_watch(&profile),
                };
                ask.flash = flash;
                self.glance(screen, &slot.id, ask).await
            }
        };
        match taken {
            Ok((g, redacted)) => {
                let note = note_for(&g, screen_cap(&profile, false), redacted);
                context.screen = Some(Box::new(note));
            }
            Err((code, line)) => {
                context.screen_failed = Some(code);
                context.screen_line = Some(line);
            }
        }
    }

    /// A prepared glance within the host's deadline, or the failure's code
    /// and line. A late answer is dropped.
    pub(crate) async fn glance(
        &self,
        screen: &Screen,
        id: &SessionId,
        ask: GlanceAsk,
    ) -> Result<(Glance, u32), (String, String)> {
        let turn = screen.turn(id).await;
        let answer = self
            .within(GLANCE_DEADLINE_MS, screen.desktop.glance(id, ask))
            .await;
        drop(turn);
        let code = match answer {
            Some(Ok(g)) => return Ok(prepare(g)),
            Some(Err(e)) => e.code.to_owned(),
            None => TIMEOUT.to_owned(),
        };
        // The permission's state is asked only after a refusal.
        let access = match code == SENSES_NOT_PERMITTED {
            true => screen.desktop.status().accessibility,
            false => harness_senses::screen::Permit::Unknown,
        };
        let line = GlanceFailure::from_code(&code, access).line();
        Err((code, line))
    }

    /// The session's held glance, when it is young enough; it is used once.
    fn held_glance(&self, screen: &Screen, id: &SessionId) -> Option<Held> {
        let held = lock(&screen.held).remove(id)?;
        (self.now().saturating_sub(held.at) <= HELD_MS).then_some(held)
    }
}

impl Host {
    /// Take a glance now and hold it for the session's next input with
    /// `screen` set, for the quick-ask panel; the preview says what it
    /// will add. For the session's owner; another caller is
    /// `Unauthorized`. A new glance replaces the held one.
    pub fn prepare_glance(&self, caller: &Caller, id: &SessionId) -> Fut<'_, GlancePreview> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            let slot = me.load(&caller, &id).await?;
            if !owner(&caller, &slot) {
                return Err(HostError::Unauthorized);
            }
            me.watch_granted(&slot).await;
            let not = |reason: String| GlancePreview {
                reason: Some(reason),
                ..GlancePreview::default()
            };
            let decision = decide(&me.screen_ask(&caller, &slot, true));
            let (Decision::Glance { flash }, Some(screen)) = (decision, &me.screen) else {
                let why = match decision {
                    Decision::Skipped(why) => why,
                    _ => "unavailable",
                };
                return Ok(not(why.into()));
            };
            lock(&screen.held).remove(&id);
            let mut ask = GlanceAsk::on_ask(&me.screen_profile(&slot));
            ask.flash = flash;
            match me.glance(screen, &id, ask).await {
                Ok((glance, redacted)) => {
                    let preview = GlancePreview {
                        included: true,
                        app: glance.app.clone(),
                        window: glance.window.clone(),
                        reason: None,
                    };
                    let at = me.now();
                    let held = Held {
                        glance,
                        redacted,
                        at,
                    };
                    lock(&screen.held).insert(id, held);
                    Ok(preview)
                }
                Err((code, _)) => Ok(not(code)),
            }
        })
    }

    /// Drop the session's held glance. For the session's owner.
    pub fn drop_glance(&self, caller: &Caller, id: &SessionId) -> Fut<'_, ()> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            let slot = me.load(&caller, &id).await?;
            if !owner(&caller, &slot) {
                return Err(HostError::Unauthorized);
            }
            if let Some(screen) = &me.screen {
                lock(&screen.held).remove(&id);
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MemoryHost;
    use harness_senses::screen::fake::ScriptedDesktop;

    #[test]
    fn a_held_glance_never_used_is_dropped_after_120_s() {
        // T-LIV-09-4
        let desk = Arc::new(ScriptedDesktop::new());
        let m = MemoryHost::builder().desktop(desk).build();
        let inner = m.host.0.clone();
        let screen = inner.screen.clone().unwrap();
        let id = SessionId::new("ses_1");
        let held = Held {
            glance: Glance::default(),
            redacted: 0,
            at: inner.now(),
        };
        lock(&screen.held).insert(id.clone(), held);
        m.advance(HELD_MS);
        assert!(lock(&screen.held).contains_key(&id));
        m.advance(1_000);
        assert!(lock(&screen.held).is_empty());
    }
}

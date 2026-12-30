// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The watch half of the scripted desktop: glances, the watch with its
//! pacer and ring, pauses, the person's list, the indicators, and the
//! counters the tests read. Time is the fake's own.

use super::script::{Fault, Scene};
use super::view::{need, normal, refuse, win, Need};
use super::ScriptedDesktop;
use crate::screen::lines::format_line;
use crate::watch::*;
use crate::SenseResult;
use harness_core::future::BoxFuture;
use harness_core::kits::computer_errors::{NO_APP, NO_WATCH, TOO_MANY};
use harness_core::senses::errors::{SENSES_NOT_PERMITTED, SENSES_UNAVAILABLE};
use harness_core::{CaptureId, Millis, SessionId};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::task::{Poll, Waker};

/// One session's watch.
pub(crate) struct Run {
    sink: Arc<dyn WatchSink>,
    pacer: Pacer,
    ring: Recall,
    paused: Option<(Millis, Millis)>,
    paused_ms: u64,
    glances: u32,
    last_timer: Millis,
}

/// What the watch half knows.
#[derive(Default)]
pub(crate) struct Watching {
    runs: HashMap<SessionId, Run>,
    pub flash_until: Option<Millis>,
    share_visible: bool,
    share_unknown: bool,
    no_indicator: bool,
    delay: u64,
    glances: u32,
    walks: u32,
    order: Vec<&'static str>,
    inflight: HashSet<SessionId>,
    overlaps: u32,
    unwatch_fails: u32,
    wakers: Vec<Waker>,
    pub mark: Option<String>,
    pub overlay_fails: Option<String>,
    locked: bool,
}

/// A watch that ended by itself, for its sink.
pub(crate) type Ended = Vec<(
    Arc<dyn WatchSink>,
    SessionId,
    &'static str,
    &'static str,
    WatchEnd,
)>;

fn end_of(run: &Run, now: Millis) -> WatchEnd {
    let open = run.paused.map_or(0, |(since, _)| now.saturating_sub(since));
    WatchEnd {
        glances: run.glances,
        paused_ms: run.paused_ms + open,
    }
}

/// The window in front, read as a glance with the cap of `ask`.
fn read_front(s: &mut Scene, ask: &GlanceAsk, at: Millis, took: u64) -> SenseResult<Glance> {
    need(s, Need::Access)?;
    let h = win(s, &s.front).cloned();
    let h = h.ok_or_else(|| refuse(NO_APP, "No app has a window on screen."))?;
    s.watch.walks += 1;
    s.watch.glances += 1;
    let excluded = is_excluded(&h.win.app.id, &h.win.title, h.win.private, &s.excluded)
        && !s.has(Fault::ReadsExcluded);
    let mut g = Glance {
        app: h.win.app.name.clone(),
        bundle: h.win.app.id.clone(),
        at,
        display: 1,
        displays: 1,
        excluded,
        took_ms: took as u32,
        ..Glance::default()
    };
    if ask.flash {
        s.watch.flash_until = Some(at + 1_000);
    }
    if excluded {
        return Ok(g);
    }
    g.window = h.win.title.clone();
    g.selection = h.win.selection.clone();
    let keeps_refs = s.has(Fault::GlanceKeepsRefs);
    let mut out: Vec<String> = Vec::new();
    let mut used = 0;
    for (i, raw) in h.win.lines.iter().enumerate() {
        let mut l = normal(raw);
        if l.states.iter().any(|x| x == "secure") && !s.has(Fault::ShowsSecret) {
            l.value = None;
        }
        l.r#ref = keeps_refs.then(|| format!("e{}", i + 1));
        let line = format_line(&l);
        if out.len() >= glance::GLANCE_ELEMENTS || used + line.len() + 1 > ask.cap + 1 {
            g.truncated = true;
            break;
        }
        used += line.len() + 1;
        out.push(line);
    }
    g.text = out.join("\n");
    Ok(g)
}

/// The watch glance of a run whose pacer says one is due.
fn watch_glance(s: &mut Scene, id: &SessionId) {
    let now = s.now;
    let ask = GlanceAsk {
        cap: glance::WATCH_GLANCE_BYTES,
        reuse_ms: 0,
        flash: false,
    };
    let Ok(g) = read_front(s, &ask, now, 0) else {
        return;
    };
    let (g, _) = prepare(g);
    let hash = glance_hash(&g);
    if let Some(run) = s.watch.runs.get_mut(id) {
        run.glances += 1;
        if run.pacer.took(&g.bundle, now, g.took_ms, &hash) {
            run.ring.push(g, now);
        }
    }
}

/// Wake held glances, end pauses that are due, and take due glances.
pub(crate) fn tick(s: &mut Scene) {
    for w in std::mem::take(&mut s.watch.wakers) {
        w.wake();
    }
    let now = s.now;
    let ids: Vec<SessionId> = s.watch.runs.keys().cloned().collect();
    for id in ids {
        let Some(run) = s.watch.runs.get_mut(&id) else {
            continue;
        };
        if let Some((since, until)) = run.paused {
            if now >= until && !s.watch.locked {
                run.paused_ms += now.saturating_sub(since);
                run.paused = None;
            }
        }
        if run.paused.is_some() {
            continue;
        }
        if s.faults.contains(&Fault::GlancesWithoutEvents) && now >= run.last_timer + 10_000 {
            run.last_timer = now;
            let window = s.front.clone();
            run.pacer.event(&WatchEvent::Focus {
                window,
                at: now.saturating_sub(300),
            });
        }
        if run.pacer.take(now).is_some() {
            watch_glance(s, &id);
        }
    }
}

/// Tell the sinks of watches that ended by themselves.
pub(crate) fn report(ended: Ended) {
    for (sink, id, reason, code, end) in ended {
        sink.ended(&id, reason, code, end);
    }
}

/// End the watches of these sessions and drop their rings.
pub(crate) fn forget(s: &mut Scene, sessions: &[SessionId]) {
    s.watch.order.push("forget");
    s.watch.runs.retain(|id, _| !sessions.contains(id));
}

impl ScriptedDesktop {
    pub(crate) fn glance_for<'a>(
        &'a self,
        id: &'a SessionId,
        ask: GlanceAsk,
    ) -> BoxFuture<'a, SenseResult<Glance>> {
        let (start, delay) = {
            let mut s = self.lock();
            count(&mut s, "glance");
            if !s.watch.inflight.insert(id.clone()) {
                s.watch.overlaps += 1;
            }
            (s.now, s.watch.delay)
        };
        Box::pin(std::future::poll_fn(move |cx| {
            let mut s = self.lock();
            if s.now < start + delay {
                s.watch.wakers.push(cx.waker().clone());
                return Poll::Pending;
            }
            s.watch.inflight.remove(id);
            if ask.reuse_ms > 0 {
                let front = s.front.clone();
                let now = s.now;
                let kept = s.watch.runs.get_mut(id).filter(|r| r.paused.is_none());
                if let Some(g) = kept.and_then(|r| r.ring.fresh(now, &front, ask.reuse_ms)) {
                    let g = g.clone();
                    s.watch.glances += 1;
                    return Poll::Ready(Ok(g));
                }
            }
            Poll::Ready(read_front(&mut s, &ask, start, delay))
        }))
    }

    pub(crate) fn start_watch(
        &self,
        id: &SessionId,
        _: &CaptureId,
        sink: Arc<dyn WatchSink>,
    ) -> SenseResult<()> {
        let mut s = self.lock();
        count(&mut s, "watch");
        need(&s, Need::Access)?;
        if s.watch.no_indicator && !s.has(Fault::WatchWithoutMark) {
            return Err(refuse(SENSES_UNAVAILABLE, "The eye mark cannot be shown."));
        }
        if s.watch.runs.contains_key(id) {
            return Err(refuse(TOO_MANY, "A watch of this session runs."));
        }
        let now = s.now;
        let run = Run {
            sink,
            pacer: Pacer::new(),
            ring: Recall::new(),
            paused: None,
            paused_ms: 0,
            glances: 0,
            last_timer: now,
        };
        s.watch.runs.insert(id.clone(), run);
        Ok(())
    }

    pub(crate) fn stop_watch(&self, id: &SessionId) -> SenseResult<WatchEnd> {
        let mut s = self.lock();
        count(&mut s, "unwatch");
        if s.watch.unwatch_fails > 0 {
            s.watch.unwatch_fails -= 1;
            return Err(refuse(
                SENSES_UNAVAILABLE,
                "The screen helper did not answer.",
            ));
        }
        let now = s.now;
        let run = s.watch.runs.remove(id);
        let run = run.ok_or_else(|| refuse(NO_WATCH, "No screen watch is running."))?;
        Ok(end_of(&run, now))
    }

    /// Pause until a time, or end the pause with `None`.
    pub(crate) fn pause(&self, id: &SessionId, until: Option<Millis>) -> SenseResult<()> {
        let mut s = self.lock();
        count(
            &mut s,
            if until.is_some() {
                "pause_watch"
            } else {
                "resume_watch"
            },
        );
        let now = s.now;
        let keeps = s.has(Fault::PauseKeepsRing);
        let run = s.watch.runs.get_mut(id);
        let run = run.ok_or_else(|| refuse(NO_WATCH, "No screen watch is running."))?;
        match (until, run.paused) {
            (Some(until), None) => {
                run.paused = Some((now, until));
                run.pacer.clear();
                if !keeps {
                    run.ring.clear();
                }
            }
            (Some(until), Some((since, _))) => run.paused = Some((since, until)),
            (None, Some((since, _))) => {
                run.paused_ms += now.saturating_sub(since);
                run.paused = None;
            }
            (None, None) => {}
        }
        Ok(())
    }

    pub(crate) fn state_of(&self, id: &SessionId) -> WatchState {
        let mut s = self.lock();
        count(&mut s, "watch_state");
        match s.watch.runs.get(id) {
            None => WatchState::Off,
            Some(r) if r.paused.is_some() => WatchState::Paused,
            Some(_) => WatchState::Running,
        }
    }

    pub(crate) fn recall_now(
        &self,
        id: &SessionId,
        minutes: u8,
        app: Option<&str>,
    ) -> SenseResult<Glance> {
        let mut s = self.lock();
        count(&mut s, "recall");
        need(&s, Need::Access)?;
        let now = s.now;
        let keeps = s.has(Fault::PauseKeepsRing);
        let person = s.excluded.clone();
        let run = s
            .watch
            .runs
            .get_mut(id)
            .filter(|r| r.paused.is_none() || keeps);
        let run = run.ok_or_else(crate::watch::no_watch)?;
        run.ring.drop_excluded(&person);
        run.ring.nearest(now, minutes, app).cloned()
    }

    pub(crate) fn entries(&self) -> Vec<String> {
        let mut s = self.lock();
        count(&mut s, "exclusions");
        s.excluded.iter().map(Exclusion::as_entry).collect()
    }

    pub(crate) fn replace_entries(&self, entries: Vec<String>) -> SenseResult<()> {
        let list = entries
            .iter()
            .map(|e| parse_exclusion(e))
            .collect::<Result<Vec<_>, _>>()?;
        let mut s = self.lock();
        count(&mut s, "set_exclusions");
        for run in s.watch.runs.values_mut() {
            run.ring.drop_excluded(&list);
        }
        s.excluded = list;
        Ok(())
    }

    pub(crate) fn shown(&self) -> Indicators {
        let mut s = self.lock();
        count(&mut s, "indicators");
        let runs = &s.watch.runs;
        let eye = match runs.values().all(|r| r.paused.is_some()) {
            _ if runs.is_empty() => EyeMark::None,
            true => EyeMark::Paused,
            false => EyeMark::Watching,
        };
        let flash = s.watch.flash_until.filter(|t| *t > s.now);
        Indicators::new(eye, share_of(&s), flash)
    }

    pub(crate) fn share(&self, visible: bool) -> ShareState {
        let mut s = self.lock();
        count(&mut s, "set_share_visible");
        s.watch.share_visible = visible;
        share_of(&s)
    }

    /// End every watch by itself.
    fn end_all(&self, reason: &'static str, code: &'static str) {
        let ended: Ended = {
            let mut s = self.lock();
            let now = s.now;
            let runs = std::mem::take(&mut s.watch.runs);
            (runs.into_iter())
                .map(|(id, r)| (r.sink.clone(), id, reason, code, end_of(&r, now)))
                .collect()
        };
        report(ended);
    }
}

/// A call of a watch method, counted and kept in order.
fn count(s: &mut Scene, method: &'static str) {
    *s.calls.entry(method).or_default() += 1;
    s.watch.order.push(method);
}

fn share_of(s: &Scene) -> ShareState {
    match (s.watch.share_unknown, s.watch.share_visible) {
        (true, _) => ShareState::Unknown,
        (false, true) => ShareState::Visible,
        (false, false) => ShareState::Hidden,
    }
}

/// Knobs.
impl ScriptedDesktop {
    /// A glance stays pending until the fake's time moved `ms` past the call.
    pub fn glance_delay(self, ms: u64) -> Self {
        self.lock().watch.delay = ms;
        self
    }

    /// Accessibility was allowed and the helper must be restarted.
    pub fn restart(self) -> Self {
        self.set_restart();
        self
    }

    /// The eye mark cannot be shown, so no watch starts.
    pub fn no_indicator(self) -> Self {
        self.lock().watch.no_indicator = true;
        self
    }

    /// The system's capture path may not honour the share mark.
    pub fn share_unknown(self) -> Self {
        self.lock().watch.share_unknown = true;
        self
    }

    /// Add a line holding `text` to the app's window.
    pub fn plant(self, app: &str, text: &str) -> Self {
        let line = format!("text \"{text}\"");
        if let Some(h) = self.lock().wins.iter_mut().find(|h| h.win.app.id == app) {
            h.win.lines.push(line);
        }
        self
    }

    /// The selected text of the app's window.
    pub fn select(self, app: &str, text: &str) -> Self {
        if let Some(h) = self.lock().wins.iter_mut().find(|h| h.win.app.id == app) {
            h.win.selection = Some(text.into());
        }
        self
    }

    /// A pointing mark with this label is over the window in front.
    pub fn mark(&self, label: &str) {
        self.lock().watch.mark = Some(label.into());
    }

    /// Leaving the overlays out of the product's own capture fails.
    pub fn overlay_fails(self, reason: &str) -> Self {
        self.lock().watch.overlay_fails = Some(reason.into());
        self
    }
}

/// Runtime controls and readers.
impl ScriptedDesktop {
    /// Accessibility is in the restart state from now on.
    pub fn set_restart(&self) {
        let mut s = self.lock();
        let mut p = s.permits();
        p.accessibility = crate::screen::Permit::Restart;
        s.permits = Some(p);
    }

    /// The eye mark cannot be shown from now on.
    pub fn break_indicator(&self) {
        self.lock().watch.no_indicator = true;
    }

    /// Report a change to every running watch, then take a glance if due.
    pub fn emit(&self, event: WatchEvent) {
        let mut s = self.lock();
        let front = s.front.clone();
        let private = win(&s, &front)
            .is_some_and(|h| is_excluded(&h.win.app.id, &h.win.title, h.win.private, &s.excluded));
        if !private {
            for run in s.watch.runs.values_mut().filter(|r| r.paused.is_none()) {
                run.pacer.event(&event);
            }
        }
        tick(&mut s);
    }

    /// The window in front changes to this app's, with these lines.
    pub fn show(&self, app: crate::screen::AppRef, title: &str, lines: &[&str]) {
        let at = {
            let mut s = self.lock();
            let lines = lines.iter().map(|l| (*l).to_owned()).collect();
            match s.wins.iter_mut().find(|h| h.win.app.id == app.id) {
                Some(h) => {
                    h.win.title = title.into();
                    h.win.lines = lines;
                    h.version += 1;
                }
                None => {
                    let mut w = super::Win::new(app.clone(), title, &[]);
                    w.lines = lines;
                    s.wins.push(super::script::Held {
                        win: w,
                        version: 0,
                        running: true,
                    });
                }
            }
            s.front = app.id.clone();
            s.now
        };
        self.emit(WatchEvent::Focus { window: app.id, at });
    }

    /// Glances taken, on ask and by the watch.
    pub fn glances(&self) -> u32 {
        self.lock().watch.glances
    }

    /// Tree walks; a reused glance adds none.
    pub fn walks(&self) -> u32 {
        self.lock().watch.walks
    }

    /// How many glances the session's ring holds.
    pub fn ring_len(&self, id: &SessionId) -> usize {
        self.lock().watch.runs.get(id).map_or(0, |r| r.ring.len())
    }

    /// The watch methods called, in order.
    pub fn order(&self) -> Vec<&'static str> {
        self.lock().watch.order.clone()
    }

    /// Calls of one session that overlapped.
    pub fn overlaps(&self) -> u32 {
        self.lock().watch.overlaps
    }

    /// The next `times` calls of `unwatch` fail and stop nothing.
    pub fn fail_unwatch(&self, times: u32) {
        self.lock().watch.unwatch_fails = times;
    }

    /// The eye mark is lost: every watch ends as failed.
    pub fn lose_indicator(&self) {
        self.end_all("failed", SENSES_UNAVAILABLE);
    }

    /// The system permission is withdrawn: every watch ends as revoked.
    pub fn revoke(&self) {
        self.end_all("revoked", SENSES_NOT_PERMITTED);
    }

    /// The screen locks: every watch pauses until it unlocks.
    pub fn lock_screen(&self) {
        let mut s = self.lock();
        s.watch.locked = true;
        let now = s.now;
        for run in s.watch.runs.values_mut().filter(|r| r.paused.is_none()) {
            run.paused = Some((now, Millis::MAX));
            run.pacer.clear();
            run.ring.clear();
        }
    }

    /// The screen unlocks.
    pub fn unlock_screen(&self) {
        let mut s = self.lock();
        s.watch.locked = false;
        let now = s.now;
        for run in s.watch.runs.values_mut() {
            if let Some((since, Millis::MAX)) = run.paused {
                run.paused_ms += now.saturating_sub(since);
                run.paused = None;
            }
        }
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`ScriptedDesktop`]: a desktop in memory, for tests. No clock of its
//! own and no pixels: a picture is a blob id, numbers and text. It keeps
//! its own time in milliseconds, which starts at 0 and moves only by
//! [`ScriptedDesktop::advance`] and by the waits and gates it scripts.
//! Every future is ready at its first poll, except a held wait.

mod act;
mod bench;
mod desk;
mod samples;
mod script;
mod view;
mod watch;

pub use script::{hostile, Effect, Fault, Sent, Win};

use super::{AppRef, Clip, DeskStatus, Recognised, ScreenAction};
use harness_core::{BlobId, SessionId};
use script::{Held, Scene};
use std::sync::{Mutex, MutexGuard};

/// A scripted desktop. Build it with the knobs, then hand it to the kit.
#[derive(Default)]
pub struct ScriptedDesktop {
    scene: Mutex<Scene>,
}

impl ScriptedDesktop {
    /// An empty desktop: no app, every permission granted.
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, Scene> {
        self.scene.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn with(self, f: impl FnOnce(&mut Scene)) -> Self {
        f(&mut self.lock());
        self
    }

    /// A window. The first app given is in front until [`Self::front`].
    pub fn window(self, win: Win) -> Self {
        self.with(|s| {
            if s.front.is_empty() {
                s.front = win.app.id.clone();
            }
            s.wins.push(Held {
                win,
                version: 0,
                running: true,
            });
        })
    }

    /// The app in front, by identifier.
    pub fn front(self, app: &str) -> Self {
        self.with(|s| s.front = app.into())
    }

    /// An app that is installed and not running.
    pub fn installed(self, app: AppRef) -> Self {
        self.with(|s| s.installed.push(app))
    }

    /// An app on the person's never-read list.
    pub fn excluded(self, app: &str) -> Self {
        let entry = crate::watch::Exclusion::App(app.to_lowercase());
        self.with(|s| s.excluded.push(entry))
    }

    /// A security prompt: takes no input.
    pub fn protected(self, app: &str) -> Self {
        self.with(|s| s.protected.push(app.into()))
    }

    /// An app where typed text can run.
    pub fn code_app(self, app: &str) -> Self {
        self.with(|s| s.code.push(app.into()))
    }

    /// What `action` on the element whose line starts `line` does (or,
    /// for an action with no element, on its text: a chord, a path).
    pub fn effect(self, app: &str, line: &str, action: ScreenAction, effect: Effect) -> Self {
        self.with(|s| s.effects.push((app.into(), line.into(), action, effect)))
    }

    /// The options of a popup.
    pub fn options(self, line: &str, options: &[&str]) -> Self {
        let options = options.iter().map(|o| (*o).to_owned()).collect();
        self.with(|s| s.options.push((line.into(), options)))
    }

    /// An app's menu items, each a whole path: `File > Export > PDF`.
    pub fn menu(self, app: &str, items: &[&str]) -> Self {
        let items = items.iter().map(|o| (*o).to_owned()).collect();
        self.with(|s| s.menus.push((app.into(), items)))
    }

    /// The element takes events only.
    pub fn no_action(self, line: &str) -> Self {
        self.with(|s| s.no_action.push(line.into()))
    }

    /// The element ignores events sent in the background.
    pub fn ignores_background(self, line: &str) -> Self {
        self.with(|s| s.ignores_background.push(line.into()))
    }

    /// The field takes text only by paste.
    pub fn paste_only(self, line: &str) -> Self {
        self.with(|s| s.paste_only.push(line.into()))
    }

    /// The field keeps this value whatever is written.
    pub fn keeps_value(self, line: &str, value: &str) -> Self {
        self.with(|s| s.keeps_value.push((line.into(), value.into())))
    }

    /// The permission states.
    pub fn permits(self, permits: DeskStatus) -> Self {
        self.with(|s| s.permits = Some(permits))
    }

    /// The helper is absent: every permit unknown, every call refused.
    pub fn absent(self) -> Self {
        self.with(|s| s.absent = true)
    }

    /// A password field holds the keyboard.
    pub fn secure_input(self, on: bool) -> Self {
        self.with(|s| s.secure_input = on)
    }

    /// Times of the person's input, in the fake's milliseconds.
    pub fn person_input(self, at: &[u64]) -> Self {
        self.with(|s| s.person_input = at.to_vec())
    }

    /// The person's input every `ms`, from 0.
    pub fn person_every(self, ms: u64) -> Self {
        self.with(|s| s.person_every = Some(ms.max(1)))
    }

    /// The person used the app's window since it was read.
    pub fn person_used(self, app: &str) -> Self {
        self.with(|s| s.person_used.push(app.into()))
    }

    /// The person stops the n-th event of the next action.
    pub fn interrupt_at(self, n: usize) -> Self {
        self.with(|s| s.interrupt_at = Some(n))
    }

    /// The app's window gains a line at a time.
    pub fn gains_line(self, app: &str, at_ms: u64, line: &str) -> Self {
        self.with(|s| s.gains.push((app.into(), at_ms, line.into())))
    }

    /// What the clipboard holds.
    pub fn clipboard(self, clip: Clip) -> Self {
        self.with(|s| s.clipboard = Some(clip))
    }

    /// The clipboard's entry is marked concealed.
    pub fn concealed(self) -> Self {
        self.with(|s| s.concealed = true)
    }

    /// The picture of an app's window: its blob, hash and recognised text.
    pub fn picture(self, app: &str, blob: &str, hash: u64, lines: Vec<Recognised>) -> Self {
        self.with(|s| {
            s.pictures
                .push((app.into(), BlobId::from(blob), hash, lines))
        })
    }

    /// Pictures take too long.
    pub fn slow_picture(self) -> Self {
        self.with(|s| s.slow_picture = true)
    }

    /// The helper cannot show that it is acting.
    pub fn no_border(self) -> Self {
        self.with(|s| s.no_border = true)
    }

    /// Waits stay pending until cancelled.
    pub fn hold_waits(self) -> Self {
        self.with(|s| s.hold_waits = true)
    }

    /// A broken rule, for the canaries.
    pub fn fault(self, fault: Fault) -> Self {
        self.with(|s| s.faults.push(fault))
    }

    /// A display inside a contained environment.
    pub fn backend_cell(self) -> Self {
        self.with(|s| s.cell = true)
    }

    /// Change the permission states now.
    pub fn set_permits(&self, permits: DeskStatus) {
        self.lock().permits = Some(permits);
    }

    /// The app's window changes: its lines become these and its state moves.
    pub fn change(&self, app: &str, lines: Vec<String>) {
        let mut s = self.lock();
        if let Some(h) = s.wins.iter_mut().find(|h| h.win.app.id == app) {
            h.win.lines = lines;
            h.version += 1;
        }
    }

    /// Let time pass: held glances wake, pauses end, a due watch glance
    /// is taken.
    pub fn advance(&self, ms: u64) {
        let mut s = self.lock();
        s.now += ms;
        watch::tick(&mut s);
    }

    /// The fake's time.
    pub fn now_ms(&self) -> u64 {
        self.lock().now
    }

    /// Everything sent to apps, in order.
    pub fn sent(&self) -> Vec<Sent> {
        self.lock().sent.clone()
    }

    /// Buttons and keys still down.
    pub fn held(&self) -> Vec<String> {
        self.lock().held_down.clone()
    }

    /// The app in front.
    pub fn front_app(&self) -> String {
        self.lock().front.clone()
    }

    /// Where the person's pointer is.
    pub fn pointer(&self) -> (i32, i32) {
        self.lock().pointer
    }

    /// The pictures stored for a session.
    pub fn blobs(&self, s: &SessionId) -> Vec<BlobId> {
        self.lock().blobs.get(s).cloned().unwrap_or_default()
    }

    /// What the clipboard holds now.
    pub fn clipboard_now(&self) -> Clip {
        let s = self.lock();
        s.clipboard.clone().unwrap_or(Clip::Other(Vec::new()))
    }

    /// When the last step in front started.
    pub fn front_step_at(&self) -> Option<u64> {
        self.lock().front_step_at
    }

    /// How many waits ended by a cancel.
    pub fn cancelled_waits(&self) -> usize {
        self.lock().cancelled_waits
    }

    /// How many calls a method received; `"*"` counts every call.
    pub fn calls(&self, method: &str) -> usize {
        let s = self.lock();
        match method {
            "*" => s.calls.values().sum(),
            m => s.calls.get(m).copied().unwrap_or(0),
        }
    }

    /// The labels pointed at, in order.
    pub fn marks(&self) -> Vec<String> {
        self.lock().marks.clone()
    }

    /// The value an element of an app's window holds now.
    pub fn value(&self, app: &str, line: &str) -> Option<String> {
        let s = self.lock();
        let h = s.wins.iter().find(|h| h.win.app.id == app)?;
        let raw = h
            .win
            .lines
            .iter()
            .find(|l| l.trim_start().starts_with(line))?;
        view::normal(raw).value
    }

    /// Whether the app runs.
    pub fn running(&self, app: &str) -> bool {
        self.lock()
            .wins
            .iter()
            .any(|h| h.win.app.id == app && h.running)
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the kit keeps per session, in memory only: the latest view of
//! each app, the pictures, the turn's action count and latch, and the
//! targets resolved between `access` and `call`.

use super::lines::Line;
use super::{AppRef, Picture, ScreenTarget, ScreenView};
use harness_core::{BlobId, CallId, SessionId};
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

/// One latest view and its parsed lines.
#[derive(Clone, Debug)]
pub(crate) struct Seen {
    pub view: ScreenView,
    pub lines: Vec<Line>,
}

/// One picture of the session, numbered from 1.
#[derive(Clone, Debug)]
pub(crate) struct Shot {
    pub n: u32,
    pub picture: Picture,
    /// For a region: the picture it was cut from. Never a coordinate space.
    pub region_of: Option<u32>,
    /// The region as the model wrote it, for "same as".
    pub region: Option<String>,
}

/// What a session's kit state holds.
#[derive(Debug)]
pub(crate) struct Desk {
    pub latest: HashMap<String, Seen>,
    /// Identifiers of `latest`, most recently read last.
    pub order: Vec<String>,
    pub last_app: Option<AppRef>,
    pub last_acted: Option<AppRef>,
    pub shots: VecDeque<Shot>,
    pub next_shot: u32,
    pub same_streak: u8,
    pub actions: u32,
    pub latched: bool,
    pub kept: HashMap<CallId, Vec<ScreenTarget>>,
    /// Points shown in this turn.
    pub points: u32,
}

impl Default for Desk {
    fn default() -> Self {
        Desk {
            latest: HashMap::new(),
            order: Vec::new(),
            last_app: None,
            last_acted: None,
            shots: VecDeque::new(),
            next_shot: 1,
            same_streak: 0,
            actions: 0,
            latched: false,
            kept: HashMap::new(),
            points: 0,
        }
    }
}

impl Desk {
    /// Keep a view as the app's latest and make it the last app.
    pub fn keep(&mut self, view: ScreenView, lines: Vec<Line>) {
        let id = view.app.id.clone();
        self.order.retain(|o| *o != id);
        self.order.push(id.clone());
        self.last_app = Some(view.app.clone());
        self.latest.insert(id, Seen { view, lines });
    }

    /// The latest view holding `r`: the last app's first, then the others,
    /// the most recently read first.
    pub fn holding(&self, r: &str) -> Option<&Seen> {
        let last = self.last_app.as_ref().map(|a| a.id.clone());
        let order = last.iter().chain(self.order.iter().rev());
        let has = |s: &&Seen| s.lines.iter().any(|l| l.r#ref.as_deref() == Some(r));
        order.filter_map(|id| self.latest.get(id)).find(has)
    }

    /// The current full picture of a window (rule 10.6).
    pub fn current(&self, app: &str, window: &str) -> Option<&Shot> {
        let mut full = self.shots.iter().rev().filter(|s| s.region_of.is_none());
        full.find(|s| s.picture.app.id == app && s.picture.window == window)
    }

    /// The blobs of every kept picture.
    pub fn blobs(&self) -> Vec<BlobId> {
        self.shots.iter().map(|s| s.picture.blob.clone()).collect()
    }
}

/// Every session's desk.
#[derive(Default)]
pub(crate) struct Desks(Mutex<HashMap<SessionId, Desk>>);

impl Desks {
    /// Work on a session's desk, made when missing.
    pub fn with<T>(&self, s: &SessionId, f: impl FnOnce(&mut Desk) -> T) -> T {
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        f(all.entry(s.clone()).or_default())
    }

    /// Take the desks of these sessions out.
    pub fn remove(&self, sessions: &[SessionId]) -> Vec<(SessionId, Desk)> {
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        sessions
            .iter()
            .filter_map(|s| all.remove_entry(s))
            .collect()
    }
}

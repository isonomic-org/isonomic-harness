// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`FakeSessions`]: scripted conversations for the tool's tests. Its
//! search runs the same matching, passages and order as
//! `harness_log::search`, over the scripted lines, so tool tests need no
//! store.

use super::PastSessions;
use harness_core::future::{ready, BoxFuture};
use harness_core::kits::memory::sessions_errors as codes;
use harness_core::search::{SessionHit, SessionHits, SessionLine, SessionQuery, PASSAGE};
use harness_core::*;
use harness_log::search::{occurrences, passage};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

struct Scripted {
    app: AppId,
    id: SessionId,
    title: Option<String>,
    updated_at: Millis,
    lines: Vec<SessionLine>,
    untrusted: bool,
    open: Option<Seq>,
}

/// Scripted conversations of one or more apps.
#[derive(Default)]
pub struct FakeSessions {
    sessions: Mutex<Vec<Scripted>>,
    slow: AtomicBool,
    searches: AtomicU64,
}

impl FakeSessions {
    /// No conversations.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add `session` of `app` with its lines.
    pub fn with(
        self,
        app: &str,
        session: &str,
        title: Option<&str>,
        updated_at: Millis,
        lines: Vec<SessionLine>,
    ) -> Self {
        self.lock().push(Scripted {
            app: AppId::from(app),
            id: SessionId::from(session),
            title: title.map(str::to_owned),
            updated_at,
            lines,
            untrusted: false,
            open: None,
        });
        self
    }

    /// Mark `session`'s hits untrusted.
    pub fn untrusted(self, session: &str) -> Self {
        self.edit(session, |s| s.untrusted = true);
        self
    }

    /// The open turn of `session` started at `seq`.
    pub fn open_turn_at(self, session: &str, seq: Seq) -> Self {
        self.edit(session, |s| s.open = Some(seq));
        self
    }

    /// Every search answers `sessions.slow`.
    pub fn slow(self) -> Self {
        self.slow.store(true, Ordering::SeqCst);
        self
    }

    /// Searches made so far.
    pub fn searches(&self) -> u64 {
        self.searches.load(Ordering::SeqCst)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Scripted>> {
        self.sessions.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn edit(&self, session: &str, f: impl Fn(&mut Scripted)) {
        let mut all = self.lock();
        all.iter_mut()
            .filter(|s| s.id.as_str() == session)
            .for_each(f);
    }

    fn answer(&self, q: &SessionQuery) -> SessionHits {
        let mut all = self.lock();
        all.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.id.cmp(&b.id)));
        let max = if q.passage == 0 { PASSAGE } else { q.passage };
        let hit = |s: &Scripted, l: Option<&SessionLine>| SessionHit {
            session: s.id.clone(),
            app: s.app.clone(),
            title: s.title.clone(),
            updated_at: s.updated_at,
            seq: l.map_or(0, |l| l.seq),
            at: l.map_or(s.updated_at, |l| l.at),
            speaker: l.map_or(search::Speaker::You, |l| l.speaker),
            passage: l.map_or(String::new(), |l| passage(&l.text, &q.words, max)),
            untrusted: s.untrusted,
        };
        let owned = |s: &&Scripted| q.owner.as_ref().is_none_or(|o| *o == s.app);
        let mut hits = Vec::new();
        if let Some(within) = &q.within {
            if let Some(s) = all.iter().filter(owned).find(|s| &s.id == within) {
                let before = |l: &&SessionLine| q.before.is_none_or(|b| l.seq < b);
                let found = s.lines.iter().filter(before);
                let found = found.filter(|l| occurrences(&l.text, &q.words) > 0);
                hits.extend(found.map(|l| hit(s, Some(l))));
            }
        } else {
            for s in all
                .iter()
                .filter(owned)
                .filter(|s| q.skip.as_ref() != Some(&s.id))
            {
                if q.words.is_empty() {
                    hits.push(hit(s, None));
                    continue;
                }
                let best = s
                    .lines
                    .iter()
                    .map(|l| (occurrences(&l.text, &q.words), l))
                    .filter(|(n, _)| *n > 0)
                    .max_by(|(a, x), (b, y)| a.cmp(b).then(x.seq.cmp(&y.seq)));
                if let Some((_, l)) = best {
                    hits.push(hit(s, Some(l)));
                }
            }
        }
        let limit = match q.limit {
            0 => 5,
            n => n as usize,
        };
        let next = (hits.len() > limit).then(|| "more".to_owned());
        hits.truncate(limit);
        SessionHits { hits, next }
    }
}

impl PastSessions for FakeSessions {
    fn search<'a>(
        &'a self,
        q: &'a SessionQuery,
    ) -> BoxFuture<'a, Result<SessionHits, &'static str>> {
        self.searches.fetch_add(1, Ordering::SeqCst);
        if self.slow.load(Ordering::SeqCst) {
            return ready(Err(codes::SLOW));
        }
        ready(Ok(self.answer(q)))
    }

    fn lines<'a>(
        &'a self,
        owner: &'a AppId,
        session: &'a SessionId,
        before: Option<Seq>,
    ) -> BoxFuture<'a, Option<(Option<String>, Vec<SessionLine>)>> {
        let all = self.lock();
        let found = all.iter().find(|s| &s.id == session && &s.app == owner);
        ready(found.map(|s| {
            let lines = s.lines.iter().filter(|l| before.is_none_or(|b| l.seq < b));
            let mark = |l: &SessionLine| SessionLine {
                untrusted: l.untrusted || s.untrusted,
                ..l.clone()
            };
            (s.title.clone(), lines.map(mark).collect())
        }))
    }

    fn open_turn(&self, session: &SessionId) -> Option<Seq> {
        self.lock().iter().find(|s| &s.id == session)?.open
    }
}

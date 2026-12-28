// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The scripted desktop as a [`Desktop`]: reads, lists, pictures, waits,
//! the clipboard and pointing. Resolving and acting are in `act`.

use super::script::{Fault, Scene};
use super::view::{need, normal, pick, read_now, readable, refuse, stale, win, Need};
use super::ScriptedDesktop;
use crate::screen::geometry::{inside, scaled};
use crate::screen::lines::format_line;
use crate::screen::*;
use crate::watch::*;
use crate::SenseResult;
use harness_core::future::{ready, BoxFuture};
use harness_core::kits::computer_errors::SECRET_CLIP;
use harness_core::senses::errors::SENSES_UNAVAILABLE;
use harness_core::{BlobId, CallId, CaptureId, Millis, SessionId};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

fn bump(s: &mut Scene, method: &'static str) {
    *s.calls.entry(method).or_default() += 1;
}

impl ScriptedDesktop {
    fn apps_now(&self, app: Option<&str>) -> SenseResult<Vec<AppWindows>> {
        let mut s = self.lock();
        bump(&mut s, "apps");
        need(&s, Need::Access)?;
        let mut out: Vec<AppWindows> = Vec::new();
        let order = (s.wins.iter().filter(|h| h.win.app.id == s.front))
            .chain(s.wins.iter().filter(|h| h.win.app.id != s.front));
        for h in order.filter(|h| h.running) {
            let excluded = super::view::excluded(&s, &h.win.app.id);
            let i = match out.iter().position(|a| a.app == h.win.app) {
                Some(i) => i,
                None => {
                    out.push(AppWindows {
                        app: h.win.app.clone(),
                        front: h.win.app.id == s.front,
                        running: true,
                        excluded,
                        windows: Vec::new(),
                    });
                    out.len() - 1
                }
            };
            if !excluded {
                out[i].windows.push(WindowInfo {
                    title: h.win.title.clone(),
                    size: h.win.size,
                    place: h.win.place,
                });
            }
        }
        let Some(want) = app else { return Ok(out) };
        let named =
            |a: &AppRef| a.id.eq_ignore_ascii_case(want) || a.name.eq_ignore_ascii_case(want);
        let running: Vec<AppWindows> = out.into_iter().filter(|a| named(&a.app)).collect();
        if !running.is_empty() {
            return Ok(running);
        }
        let installed = s.installed.iter().filter(|a| named(a)).map(|a| AppWindows {
            app: a.clone(),
            front: false,
            running: false,
            excluded: super::view::excluded(&s, &a.id),
            windows: Vec::new(),
        });
        Ok(installed.collect())
    }

    fn read_app(&self, session: &SessionId, app: Option<&str>) -> SenseResult<ScreenView> {
        let mut s = self.lock();
        bump(&mut s, "read");
        need(&s, Need::Access)?;
        let (h, skipped) = pick(&s, app)?;
        let id = h.win.app.id.clone();
        Ok(read_now(&mut s, session, &id, skipped))
    }

    fn take_picture(&self, session: &SessionId, ask: &PictureAsk) -> SenseResult<Picture> {
        let mut s = self.lock();
        bump(&mut s, "picture");
        need(&s, Need::Recording)?;
        if s.slow_picture {
            return Err(refuse(SENSES_UNAVAILABLE, "The picture took too long."));
        }
        let (app, window, size, native, version, mut left_out) = match ask.app.as_deref() {
            Some("screen") => {
                let left = (s.wins.iter().filter(|h| h.running))
                    .filter_map(|h| readable(&s, h).err().map(|e| (e, h)))
                    .map(|(e, h)| match e.code {
                        harness_core::kits::computer_errors::EXCLUDED_APP => {
                            format!("{} (excluded)", h.win.app.name)
                        }
                        _ => "a private window".to_owned(),
                    });
                let left: Vec<String> = left.collect();
                let display = AppRef {
                    id: "screen".into(),
                    name: "the main display".into(),
                };
                (display, String::new(), (1440, 900), (2880, 1800), 0, left)
            }
            other => {
                let (h, _) = pick(&s, other)?;
                let w = &h.win;
                (
                    w.app.clone(),
                    w.title.clone(),
                    w.size,
                    w.native,
                    h.version,
                    Vec::new(),
                )
            }
        };
        left_out.dedup();
        let (pw, ph, scale) = match ask.region {
            None => scaled(native, ask.long_edge),
            Some((r, of)) => {
                inside(r, of)?;
                let to_native = |v: u32, n: u32, o: u32| {
                    (u64::from(v) * u64::from(n) / u64::from(o.max(1))) as u32
                };
                let n = (
                    to_native(r.w, native.0, of.0),
                    to_native(r.h, native.1, of.1),
                );
                scaled(n, ask.long_edge)
            }
        };
        let scripted = s.pictures.iter().find(|p| p.0 == app.id).cloned();
        let uses = s.picture_uses.entry(app.id.clone()).or_insert(0);
        *uses += 1;
        let n = *uses;
        let (blob, hash, lines) = match scripted {
            Some((_, blob, hash, lines)) => {
                let blob = match n {
                    1 => blob,
                    n => BlobId::new(format!("{blob}.{n}")),
                };
                (blob, hash, Some(lines))
            }
            None => {
                let blob = BlobId::new(format!("blb_{}_{n}", app.id));
                let boxes = win(&s, &app.id).and_then(|h| h.win.no_tree.clone());
                (blob, version + 1, boxes.or(Some(Vec::new())))
            }
        };
        s.blobs
            .entry(session.clone())
            .or_default()
            .push(blob.clone());
        Ok(Picture {
            blob,
            bytes: u64::from(pw) * u64::from(ph) / 8,
            hash,
            width: pw,
            height: ph,
            scale,
            app,
            window,
            window_size: size,
            lines,
            left_out,
            overlay: crate::watch::Overlay::NotTaken,
        })
    }

    fn point_at(
        &self,
        session: &SessionId,
        state: u64,
        element: &str,
        label: &str,
    ) -> SenseResult<Pointed> {
        let mut s = self.lock();
        bump(&mut s, "point");
        need(&s, Need::Access)?;
        let snap = s
            .snaps
            .get(&(session.clone(), state))
            .cloned()
            .ok_or_else(stale)?;
        let h = win(&s, &snap.app).ok_or_else(stale)?;
        if h.version != snap.version && !s.has(Fault::KeepsRefs) {
            return Err(stale());
        }
        let (_, _, raw) = snap
            .refs
            .iter()
            .find(|(r, _, _)| r == element)
            .ok_or_else(stale)?;
        let l = normal(raw);
        let shown = h.win.place == WindowPlace::OnScreen;
        let label_of = crate::screen::lines::Line {
            depth: 0,
            value: None,
            states: Vec::new(),
            r#ref: None,
            ..l
        };
        s.marks.push(label.to_owned());
        Ok(Pointed {
            label: format_line(&label_of),
            shown,
        })
    }

    fn wait_now(&self, session: &SessionId, ask: &WaitAsk) -> SenseResult<Option<Waited>> {
        let mut s = self.lock();
        bump(&mut s, "wait");
        need(&s, Need::Access)?;
        if s.hold_waits {
            return Ok(None);
        }
        let start = s.now;
        let needle = ask.text.to_ascii_lowercase();
        let holds = |s: &Scene| {
            win(s, &ask.app).is_some_and(|h| {
                h.win
                    .lines
                    .iter()
                    .any(|l| l.to_ascii_lowercase().contains(&needle))
            })
        };
        let mut met = false;
        if !needle.is_empty() {
            if holds(&s) != ask.gone {
                met = true;
            } else if !ask.gone {
                let gain = (s.gains.iter())
                    .filter(|g| {
                        g.0 == ask.app
                            && g.1 <= start + ask.ms
                            && g.2.to_ascii_lowercase().contains(&needle)
                    })
                    .map(|g| (g.1, g.2.clone()))
                    .min_by_key(|g| g.0);
                if let Some((at, line)) = gain {
                    s.now = at.max(start);
                    if let Some(h) = s.wins.iter_mut().find(|h| h.win.app.id == ask.app) {
                        h.win.lines.push(line);
                        h.version += 1;
                    }
                    met = true;
                }
            }
        }
        if !met {
            s.now = start + ask.ms;
        }
        let view = (met && !ask.gone).then(|| read_now(&mut s, session, &ask.app, Vec::new()));
        Ok(Some(Waited {
            met,
            after_ms: s.now - start,
            view,
        }))
    }
}

/// A wait the script holds until its call is cancelled.
struct HeldWait<'a> {
    desk: &'a ScriptedDesktop,
    key: (SessionId, CallId),
    start: u64,
}

impl Future for HeldWait<'_> {
    type Output = SenseResult<Waited>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut s = self.desk.lock();
        if s.cancelled.remove(&self.key) {
            s.cancelled_waits += 1;
            let after_ms = s.now - self.start;
            return Poll::Ready(Ok(Waited {
                met: false,
                after_ms,
                view: None,
            }));
        }
        s.waiting.push((self.key.clone(), cx.waker().clone()));
        Poll::Pending
    }
}

impl Desktop for ScriptedDesktop {
    fn status(&self) -> DeskStatus {
        self.lock().permits()
    }

    fn apps<'a>(
        &'a self,
        _: &'a SessionId,
        app: Option<&'a str>,
    ) -> BoxFuture<'a, SenseResult<Vec<AppWindows>>> {
        ready(self.apps_now(app))
    }

    fn read<'a>(
        &'a self,
        s: &'a SessionId,
        app: Option<&'a str>,
    ) -> BoxFuture<'a, SenseResult<ScreenView>> {
        ready(self.read_app(s, app))
    }

    fn picture<'a>(
        &'a self,
        s: &'a SessionId,
        ask: &'a PictureAsk,
    ) -> BoxFuture<'a, SenseResult<Picture>> {
        ready(self.take_picture(s, ask))
    }

    fn discard<'a>(&'a self, s: &'a SessionId, blobs: &'a [BlobId]) -> BoxFuture<'a, ()> {
        let mut scene = self.lock();
        bump(&mut scene, "discard");
        if let Some(kept) = scene.blobs.get_mut(s) {
            kept.retain(|b| !blobs.contains(b));
        }
        ready(())
    }

    fn target<'a>(&'a self, ask: &'a ScreenAsk) -> BoxFuture<'a, SenseResult<ScreenTarget>> {
        ready(self.resolve(ask))
    }

    fn act<'a>(&'a self, at: &'a ScreenTarget) -> BoxFuture<'a, SenseResult<ScreenActed>> {
        ready(self.run(at))
    }

    fn point<'a>(
        &'a self,
        s: &'a SessionId,
        state: u64,
        element: &'a str,
        label: &'a str,
    ) -> BoxFuture<'a, SenseResult<Pointed>> {
        ready(self.point_at(s, state, element, label))
    }

    fn wait<'a>(
        &'a self,
        s: &'a SessionId,
        call: &'a CallId,
        ask: &'a WaitAsk,
    ) -> BoxFuture<'a, SenseResult<Waited>> {
        match self.wait_now(s, ask) {
            Ok(Some(w)) => ready(Ok(w)),
            Err(e) => ready(Err(e)),
            Ok(None) => {
                let start = self.lock().now;
                Box::pin(HeldWait {
                    desk: self,
                    key: (s.clone(), call.clone()),
                    start,
                })
            }
        }
    }

    fn cancel(&self, s: &SessionId, call: &CallId) {
        let mut scene = self.lock();
        let key = (s.clone(), call.clone());
        let woken: Vec<_> = scene
            .waiting
            .iter()
            .filter(|(k, _)| *k == key)
            .map(|(_, w)| w.clone())
            .collect();
        scene.waiting.retain(|(k, _)| *k != key);
        if !woken.is_empty() {
            scene.cancelled.insert(key);
        }
        drop(scene);
        woken.into_iter().for_each(|w| w.wake());
    }

    fn clip_read<'a>(&'a self, _: &'a SessionId) -> BoxFuture<'a, SenseResult<Clip>> {
        let mut s = self.lock();
        bump(&mut s, "clip_read");
        if let Err(e) = need(&s, Need::Access) {
            return ready(Err(e));
        }
        if s.concealed && !s.has(Fault::LeaksClip) {
            let m = "The clipboard holds something marked private. It was not read.";
            return ready(Err(refuse(SECRET_CLIP, m)));
        }
        ready(Ok(s.clipboard.clone().unwrap_or(Clip::Other(Vec::new()))))
    }

    fn clip_write<'a>(&'a self, s: &'a SessionId, text: &'a str) -> BoxFuture<'a, SenseResult<()>> {
        let mut scene = self.lock();
        bump(&mut scene, "clip_write");
        if let Err(e) = need(&scene, Need::Access) {
            return ready(Err(e));
        }
        let before = scene.clipboard.clone().unwrap_or(Clip::Other(Vec::new()));
        scene.kept_clip.entry(s.clone()).or_insert(before);
        scene.clipboard = Some(Clip::Text(text.into()));
        scene.concealed = false;
        ready(Ok(()))
    }

    fn clip_restore<'a>(&'a self, s: &'a SessionId) -> BoxFuture<'a, SenseResult<bool>> {
        let mut scene = self.lock();
        bump(&mut scene, "clip_restore");
        let kept = scene.kept_clip.remove(s);
        let found = kept.is_some();
        if kept.is_some() {
            scene.clipboard = kept;
        }
        ready(Ok(found))
    }

    fn glance<'a>(
        &'a self,
        s: &'a SessionId,
        ask: GlanceAsk,
    ) -> BoxFuture<'a, SenseResult<Glance>> {
        self.glance_for(s, ask)
    }

    fn watch<'a>(
        &'a self,
        s: &'a SessionId,
        c: &'a CaptureId,
        sink: Arc<dyn WatchSink>,
    ) -> BoxFuture<'a, SenseResult<()>> {
        ready(self.start_watch(s, c, sink))
    }

    fn unwatch<'a>(&'a self, s: &'a SessionId) -> BoxFuture<'a, SenseResult<WatchEnd>> {
        ready(self.stop_watch(s))
    }

    fn pause_watch<'a>(
        &'a self,
        s: &'a SessionId,
        until: Millis,
    ) -> BoxFuture<'a, SenseResult<()>> {
        ready(self.pause(s, Some(until)))
    }

    fn resume_watch<'a>(&'a self, s: &'a SessionId) -> BoxFuture<'a, SenseResult<()>> {
        ready(self.pause(s, None))
    }

    fn watch_state<'a>(&'a self, s: &'a SessionId) -> BoxFuture<'a, WatchState> {
        ready(self.state_of(s))
    }

    fn recall<'a>(
        &'a self,
        s: &'a SessionId,
        minutes: u8,
        app: Option<&'a str>,
    ) -> BoxFuture<'a, SenseResult<Glance>> {
        ready(self.recall_now(s, minutes, app))
    }

    fn exclusions(&self) -> BoxFuture<'_, SenseResult<Vec<String>>> {
        ready(Ok(self.entries()))
    }

    fn set_exclusions(&self, entries: Vec<String>) -> BoxFuture<'_, SenseResult<()>> {
        ready(self.replace_entries(entries))
    }

    fn indicators(&self) -> BoxFuture<'_, SenseResult<Indicators>> {
        ready(Ok(self.shown()))
    }

    fn set_share_visible(&self, visible: bool) -> BoxFuture<'_, SenseResult<ShareState>> {
        ready(Ok(self.share(visible)))
    }

    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        let mut s = self.lock();
        bump(&mut s, "forget");
        s.snaps.retain(|(id, _), _| !sessions.contains(id));
        s.kept_clip.retain(|id, _| !sessions.contains(id));
        s.blobs.retain(|id, _| !sessions.contains(id));
        super::watch::forget(&mut s, sessions);
        ready(())
    }

    fn backend(&self) -> &'static str {
        match self.lock().cell {
            true => "cell",
            false => "host",
        }
    }
}

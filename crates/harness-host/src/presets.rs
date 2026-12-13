// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Presets: the built-ins and each app's own. An app's presets are kept
//! in a [`PresetStore`], every version of them, so a host that starts
//! again runs each session on the preset it was created from. A purge
//! deletes sessions and leaves them; `remove_app` deletes them too.

use crate::exec::lock;
use crate::host::{Host, Inner};
use crate::types::*;
use harness_core::future::{ready, BoxFuture};
use harness_core::*;
use harness_log::StoreError;
use harness_preset::{parse, Diagnostic, Preset, Severity};
use std::collections::BTreeMap;
use std::sync::Mutex;

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// One version of an app's preset, as it is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetRecord {
    /// The app that owns it.
    pub owner: AppId,
    /// The preset.
    pub id: PresetId,
    /// The version the host gave it.
    pub version: u32,
    /// The TOML text, as the app wrote it.
    pub text: String,
}

/// Where apps' presets live. The engine implements it; [`MemoryPresets`]
/// is the in-memory version. The host reads every record once, before
/// its first call that needs a preset.
pub trait PresetStore: Send + Sync {
    /// Keep one version of a preset, in place of any record of the same
    /// owner, id and version. The host writes a version again only after
    /// a `put` of it that answered an error or was dropped before it
    /// answered, and then with the text of the later call: a `put` that
    /// was dropped must not land after a later one of the same version.
    /// The host calls `remove` for an owner only once every `put` of its
    /// records has answered or been dropped; a dropped `put` must not
    /// land after that `remove` either.
    fn put<'a>(&'a self, record: &'a PresetRecord) -> BoxFuture<'a, Result<(), StoreError>>;
    /// Every record kept, of every app, in any order.
    fn list(&self) -> BoxFuture<'_, Result<Vec<PresetRecord>, StoreError>>;
    /// Delete every record of `owner`: all its presets, every version,
    /// with their text. Deleting for an owner that has none is fine. A
    /// `remove` that answered an error or was dropped may have deleted
    /// some of them; it must not delete a record `put` after it answered
    /// or was dropped. The host puts no record of `owner` after such a
    /// `remove` until a later one has answered `Ok`.
    fn remove<'a>(&'a self, owner: &'a AppId) -> BoxFuture<'a, Result<(), StoreError>>;
}

/// An in-memory [`PresetStore`].
#[derive(Debug, Default)]
pub struct MemoryPresets(Mutex<BTreeMap<(AppId, PresetId, u32), String>>);

impl PresetStore for MemoryPresets {
    fn put<'a>(&'a self, r: &'a PresetRecord) -> BoxFuture<'a, Result<(), StoreError>> {
        let key = (r.owner.clone(), r.id.clone(), r.version);
        lock(&self.0).insert(key, r.text.clone());
        ready(Ok(()))
    }

    fn list(&self) -> BoxFuture<'_, Result<Vec<PresetRecord>, StoreError>> {
        let all = lock(&self.0);
        let records = all.iter().map(|((owner, id, version), text)| PresetRecord {
            owner: owner.clone(),
            id: id.clone(),
            version: *version,
            text: text.clone(),
        });
        ready(Ok(records.collect()))
    }

    fn remove<'a>(&'a self, owner: &'a AppId) -> BoxFuture<'a, Result<(), StoreError>> {
        lock(&self.0).retain(|(o, _, _), _| o != owner);
        ready(Ok(()))
    }
}

fn error(path: &str, message: String) -> Diagnostic {
    Diagnostic {
        severity: Severity::Error,
        path: path.into(),
        message,
    }
}

/// A diagnostic for `what` when it takes more than `MESSAGE_MAX` bytes
/// as JSON.
fn too_big(path: &str, what: &str, bytes: usize) -> Option<Diagnostic> {
    (bytes > MESSAGE_MAX).then(|| {
        let said =
            format!("The {what} takes {bytes} bytes as JSON, more than the {MESSAGE_MAX} allowed.");
        error(path, said)
    })
}

fn failed(diagnostics: &[Diagnostic]) -> bool {
    diagnostics.iter().any(|d| d.severity == Severity::Error)
}

type Key = (Option<AppId>, PresetId);

/// Holds a preset's name while a version of it is written to the store,
/// and lets go of it when the call ends or is dropped.
struct Writing<'a>(&'a Inner, Key);

impl Drop for Writing<'_> {
    fn drop(&mut self) {
        lock(&self.0.state).presets_writing.remove(&self.1);
    }
}

/// Holds an app's presets while they are removed from the store, and lets
/// go of them when the call ends or is dropped.
pub(crate) struct Removing<'a>(&'a Inner, AppId);

impl Drop for Removing<'_> {
    fn drop(&mut self) {
        lock(&self.0.state).presets_removing.remove(&self.1);
    }
}

/// Lets the host forget an app's presets once the store was asked to
/// delete them: when it answered `Ok`, and when the call was dropped
/// before it answered, since the store may have deleted some of them.
/// On an error the host keeps them, as the call answers. Until a removal
/// answers `Ok`, the app stores no preset.
struct Forget<'a> {
    host: &'a Inner,
    app: &'a AppId,
    answered: Option<bool>,
}

impl Drop for Forget<'_> {
    fn drop(&mut self) {
        let mut st = lock(&self.host.state);
        if self.answered == Some(true) {
            st.presets_unremoved.remove(self.app);
        } else {
            st.presets_unremoved.insert(self.app.clone());
        }
        if self.answered == Some(false) {
            return;
        }
        st.presets
            .retain(|(owner, _), _| owner.as_ref() != Some(self.app));
        st.removals += 1;
        let at = st.removals;
        st.last_removal.insert(self.app.clone(), at);
    }
}

impl Inner {
    /// How many times apps' presets have left the host. A create takes
    /// this before it reads its preset, and hands it to `admit`.
    pub(crate) fn removals(&self) -> u64 {
        lock(&self.state).removals
    }

    /// A preset the app may use: its own first, then a built-in. A given
    /// version, or the latest.
    pub(crate) fn preset(
        &self,
        owner: &AppId,
        id: &PresetId,
        version: Option<u32>,
    ) -> Option<StoredPreset> {
        let st = lock(&self.state);
        let pick = |list: &Vec<StoredPreset>| match version {
            Some(v) => list.iter().find(|p| p.reference.version == v).cloned(),
            None => list.last().cloned(),
        };
        st.presets
            .get(&(Some(owner.clone()), id.clone()))
            .and_then(pick)
            .or_else(|| st.presets.get(&(None, id.clone())).and_then(pick))
    }

    /// The preset a stored session runs on: the version it was created
    /// from. A built-in whose version has moved on runs on the built-in of
    /// the same name as it is now. A session never runs on another preset:
    /// when its own is not kept, or no longer passes, it does not load.
    /// A session records only a name and a version, so while the app has a
    /// preset of that name, only the app's versions are looked at. A new
    /// built-in that takes a name an app already uses leaves that app's
    /// sessions under the name unable to load, rather than run on it,
    /// for as long as the app's records are kept: with every record of
    /// that name gone from the store, nothing tells such a session from
    /// one made on the built-in.
    pub(crate) async fn preset_of(
        &self,
        app: &AppId,
        wanted: &PresetRef,
    ) -> Result<Preset, HostError> {
        self.read_presets().await?;
        let found = {
            let st = lock(&self.state);
            let pick = |v: &Vec<StoredPreset>| {
                let exact = v.iter().find(|p| p.reference.version == wanted.version);
                exact.cloned()
            };
            match st.presets.get(&(Some(app.clone()), wanted.id.clone())) {
                // The app has a preset of that name: the session was made
                // from it, so a built-in never stands in for it.
                Some(own) => pick(own),
                None => st
                    .presets
                    .get(&(None, wanted.id.clone()))
                    .and_then(|v| pick(v).or_else(|| v.last().cloned())),
            }
        };
        let stored = found.ok_or_else(|| HostError::PresetMissing(wanted.clone()))?;
        stored
            .preset
            .ok_or(HostError::InvalidPreset(stored.diagnostics))
    }

    /// Hold `app`'s presets for their removal: no version of them is
    /// stored from here until the answer is dropped. Refused with
    /// `InvalidInput` while one is being stored or another removal runs.
    pub(crate) async fn removing_presets(&self, app: &AppId) -> Result<Removing<'_>, HostError> {
        self.read_presets().await?;
        let mut st = lock(&self.state);
        let own = |(owner, _): &Key| owner.as_ref() == Some(app);
        if st.presets_writing.iter().any(own) || !st.presets_removing.insert(app.clone()) {
            let said = "A preset of this app is being stored or removed. Try again.";
            return Err(HostError::InvalidInput(said.into()));
        }
        Ok(Removing(self, app.clone()))
    }

    /// Delete every preset `app` stored, every version with its text:
    /// from the preset store first, then from the host. Dropped while the
    /// store works, the host forgets them all the same. After an error or
    /// a drop the app stores none until a later removal ends.
    pub(crate) async fn drop_presets(&self, app: &AppId) -> Result<(), HostError> {
        let mut forget = Forget {
            host: self,
            app,
            answered: None,
        };
        let removed = self.deps.presets.remove(app).await;
        forget.answered = Some(removed.is_ok());
        Ok(removed?)
    }

    /// The parsed form of a preset's text and what validation found,
    /// against the host's ceiling as it is now and the input bound: the
    /// prompt it composes reaches the log with every session that uses
    /// it, and escapes can make it longer than the text.
    fn checked(&self, text: &str) -> (Option<Preset>, Vec<Diagnostic>) {
        let parsed = parse(text);
        let mut diagnostics = parsed.diagnostics;
        if let Some(p) = &parsed.preset {
            diagnostics.extend(p.check_ceiling(&self.cfg.ceiling));
            let prompt = harness_log::json_len(&p.system_prompt());
            diagnostics.extend(too_big("prompt", "composed prompt", prompt));
        }
        (parsed.preset, diagnostics)
    }

    /// Read the apps' presets from the store, once. Until that has
    /// worked, every call that needs a preset answers the store's error.
    pub(crate) async fn read_presets(&self) -> Result<(), HostError> {
        if lock(&self.state).presets_read {
            return Ok(());
        }
        let mut records = self.deps.presets.list().await?;
        records.sort_by(|a, b| (&a.owner, &a.id, a.version).cmp(&(&b.owner, &b.id, b.version)));
        let mut st = lock(&self.state);
        if st.presets_read {
            return Ok(());
        }
        for r in records {
            let (mut preset, mut diagnostics) = self.checked(&r.text);
            // What `put_preset` refuses is not taken from the store
            // either: a text over the bound, or one that names another
            // id or version than it is kept under. A session records the
            // id and version its preset's text names.
            diagnostics.extend(too_big("", "preset", harness_log::json_len(&r.text)));
            let named = preset.as_ref().map(|p| &p.reference);
            if named.is_some_and(|n| n.id != r.id) {
                diagnostics.push(error("id", format!("is kept as \"{}\"", r.id)));
            }
            if named.is_some_and(|n| n.version != r.version) {
                let said = format!("is kept as version {}", r.version);
                diagnostics.push(error("version", said));
            }
            // Kept before built-in ids were refused: it runs no session,
            // and never the built-in in its place.
            if st.presets.contains_key(&(None, r.id.clone())) {
                diagnostics.push(error("id", builtin_taken(&r.id)));
            }
            if failed(&diagnostics) {
                preset = None;
            }
            let key = (Some(r.owner.clone()), r.id.clone());
            st.presets.entry(key).or_default().push(StoredPreset {
                reference: PresetRef {
                    id: r.id,
                    version: r.version,
                },
                owner: Some(r.owner),
                text: r.text,
                preset,
                diagnostics,
            });
        }
        st.presets_read = true;
        Ok(())
    }
}

impl Host {
    /// Built-in presets and the caller's own (the shell sees every app's).
    pub fn list_presets(&self, caller: &Caller) -> Fut<'_, Vec<PresetSummary>> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            me.read_presets().await?;
            let st = lock(&me.state);
            Ok(st
                .presets
                .iter()
                .filter(|((owner, _), _)| owner.as_ref().is_none_or(|o| caller.scope.sees(o)))
                .filter_map(|(_, versions)| versions.last())
                .map(|p| PresetSummary {
                    reference: p.reference.clone(),
                    owner: p.owner.clone(),
                    name: p
                        .preset
                        .as_ref()
                        .map_or_else(|| p.reference.id.to_string(), |x| x.name.clone()),
                    diagnostics: p.diagnostics.clone(),
                })
                .collect())
        })
    }

    /// A preset's latest version: the caller's own first, then built-in.
    pub fn get_preset(&self, caller: &Caller, id: &PresetId) -> Fut<'_, StoredPreset> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            me.read_presets().await?;
            let st = lock(&me.state);
            let own = caller
                .scope
                .app()
                .and_then(|a| st.presets.get(&(Some(a.clone()), id.clone())));
            own.or_else(|| st.presets.get(&(None, id.clone())))
                .and_then(|v| v.last().cloned())
                .ok_or(HostError::NotFound)
        })
    }

    /// Validate and store a new version of one of the caller's presets.
    /// Limits and autonomy may only tighten the host's ceiling. An invalid
    /// preset is stored (and listed) with its diagnostics, except one
    /// under a built-in's id, which is refused and not stored. The version is
    /// written to the preset store first: one the store did not take is
    /// not kept, and the call answers the store's error.
    pub fn put_preset(&self, caller: &Caller, toml: String) -> Fut<'_, PresetRef> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            let Scope::App { app, .. } = &caller.scope else {
                return Err(HostError::Unauthorized);
            };
            // Its text reaches the log with every session that uses it.
            if let Some(d) = too_big("", "preset", harness_log::json_len(&toml)) {
                return Err(HostError::InvalidPreset(vec![d]));
            }
            me.read_presets().await?;
            let (mut preset, mut diagnostics) = me.checked(&toml);
            let id = preset
                .as_ref()
                .map(|p| p.reference.id.clone())
                .or_else(|| toml_id(&toml))
                .ok_or_else(|| HostError::InvalidPreset(diagnostics.clone()))?;
            let key = (Some(app.clone()), id.clone());
            let (reference, writing) = {
                let mut st = lock(&me.state);
                // A session records only a preset's name and version, so
                // an app's preset never shares a name with a built-in.
                if st.presets.contains_key(&(None, id.clone())) {
                    diagnostics.push(error("id", builtin_taken(&id)));
                    return Err(HostError::InvalidPreset(diagnostics));
                }
                let latest = st
                    .presets
                    .get(&key)
                    .and_then(|v| v.last())
                    .map_or(0, |v| v.reference.version);
                let Some(next) = latest.checked_add(1) else {
                    let said = format!("the stored version {latest} is the last one");
                    diagnostics.push(error("version", said));
                    return Err(HostError::InvalidPreset(diagnostics));
                };
                if st.presets_removing.contains(app) {
                    let said = "this app's presets are being removed".to_owned();
                    diagnostics.push(error("", said));
                    return Err(HostError::InvalidPreset(diagnostics));
                }
                if st.presets_unremoved.contains(app) {
                    let said = "a removal of this app did not end".to_owned();
                    diagnostics.push(error("", said));
                    return Err(HostError::InvalidPreset(diagnostics));
                }
                // One version of a preset is written at a time, so two
                // calls never take the same number.
                if !st.presets_writing.insert(key.clone()) {
                    let said = "another version of this preset is being stored".to_owned();
                    diagnostics.push(error("version", said));
                    return Err(HostError::InvalidPreset(diagnostics));
                }
                let version = preset.as_ref().map_or(next, |p| p.reference.version);
                if version <= latest {
                    let said = format!("must be greater than the stored version {latest}");
                    diagnostics.push(error("version", said));
                }
                let version = version.max(next);
                (PresetRef { id, version }, Writing(&me, key.clone()))
            };
            let failed = failed(&diagnostics);
            if failed {
                preset = None;
            }
            let record = PresetRecord {
                owner: app.clone(),
                id: reference.id.clone(),
                version: reference.version,
                text: toml,
            };
            me.deps.presets.put(&record).await?;
            let stored = StoredPreset {
                reference: reference.clone(),
                owner: Some(app.clone()),
                text: record.text,
                preset,
                diagnostics: diagnostics.clone(),
            };
            lock(&me.state).presets.entry(key).or_default().push(stored);
            drop(writing);
            if failed {
                Err(HostError::InvalidPreset(diagnostics))
            } else {
                Ok(reference)
            }
        })
    }
}

fn builtin_taken(id: &PresetId) -> String {
    format!("\"{id}\" is the id of a built-in preset")
}

/// The `id` of TOML that did not validate, so it can still be listed.
fn toml_id(text: &str) -> Option<PresetId> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == "id").then(|| PresetId::from(v.trim().trim_matches('"')))
    })
}

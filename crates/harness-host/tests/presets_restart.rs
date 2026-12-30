// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! An app's presets outlast the host: a restarted host runs each session
//! on the preset it was created from, and never on another one.

#![allow(deprecated)]
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_host::*;
use harness_log::{MemoryStore, SessionStore, StoreError};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

/// What outlasts a host: the logs and rows, and the presets.
#[derive(Clone, Default)]
struct Disk {
    store: Arc<MemoryStore>,
    presets: Arc<Shaky>,
}

/// A preset store that can be made to fail.
#[derive(Default)]
struct Shaky {
    inner: MemoryPresets,
    down: AtomicBool,
    /// While set, a `put` does not answer.
    stuck: AtomicBool,
}

impl PresetStore for Shaky {
    fn put<'a>(&'a self, record: &'a PresetRecord) -> BoxFuture<'a, Result<(), StoreError>> {
        if self.down.load(SeqCst) {
            return Box::pin(async { Err(StoreError::Backend("no room".into())) });
        }
        Box::pin(async move {
            let free = |_: &mut Context<'_>| match self.stuck.load(SeqCst) {
                true => Poll::Pending,
                false => Poll::Ready(()),
            };
            std::future::poll_fn(free).await;
            self.inner.put(record).await
        })
    }
    fn list(&self) -> BoxFuture<'_, Result<Vec<PresetRecord>, StoreError>> {
        if self.down.load(SeqCst) {
            return Box::pin(async { Err(StoreError::Backend("not there".into())) });
        }
        self.inner.list()
    }
    fn remove<'a>(&'a self, owner: &'a AppId) -> BoxFuture<'a, Result<(), StoreError>> {
        if self.down.load(SeqCst) {
            return Box::pin(async { Err(StoreError::Backend("not there".into())) });
        }
        self.inner.remove(owner)
    }
}

struct Rig {
    host: Host,
    model: Arc<ScriptedModel>,
    spawner: Arc<MemorySpawner>,
    app: Caller,
}

/// A host over what is on `disk`, as the engine builds one when it starts.
fn start(disk: &Disk, cfg: HostConfig) -> Rig {
    let clock = Arc::new(ManualClock::new(1_794_646_800_000));
    let spawner = Arc::new(MemorySpawner::new(clock.clone()));
    let model = Arc::new(ScriptedModel::default());
    let deps = Deps {
        store: disk.store.clone(),
        model: model.clone(),
        clients: Arc::new(MemoryClients::default()),
        scopes: Arc::new(MemoryScopes::default()),
        blobs: Arc::new(MemoryBlobs::default()),
        spawner: spawner.clone(),
        clock,
        executor: Arc::new(InProcessExecutor::new(spawner.clone())),
        locale: Arc::new(FixedLocale),
        grants: None,
        files: None,
        skills: None,
        web: Default::default(),
        presets: disk.presets.clone(),
        exec: None,
        notifier: None,
        kits: Vec::new(),
        results: std::sync::Arc::new(harness_tools::MemoryResults::new()),
        desktop: None,
    };
    Rig {
        host: Host::new(deps, cfg),
        model,
        spawner,
        app: Caller::app("notes", AppKind::FirstParty),
    }
}

fn text(id: &str, version: u32, prompt: &str, tokens: u64) -> String {
    format!(
        "id = \"{id}\"\nversion = {version}\n[persona]\nprompt = \"{prompt}\"\n\
         [model]\nid = \"test:mine\"\n\
         [limits]\ntokens = {tokens}\nsteps = 4\nwall_ms = 1000\n"
    )
}

impl Rig {
    fn block_on<T>(&self, fut: impl std::future::Future<Output = T>) -> T {
        let out = self.spawner.block_on(fut);
        self.spawner.run();
        out
    }

    fn put(&self, toml: String) -> Result<PresetRef, HostError> {
        self.block_on(self.host.put_preset(&self.app, toml))
    }

    fn create(&self, preset: &str) -> SessionId {
        let id = PresetId::from(preset);
        let made = self
            .host
            .create_session(&self.app, &id, CreateOptions::default());
        self.block_on(made).unwrap()
    }

    fn open(&self, s: &SessionId) -> Result<SessionSnapshot, HostError> {
        self.block_on(self.host.open_session(&self.app, s))
    }

    /// One turn; the system text and the model of its first request.
    fn turn(&self, s: &SessionId) -> (String, String) {
        let before = self.model.requests.lock().unwrap().len();
        self.model.text("Yes.");
        let input = Input {
            content: vec![Block::text("Still there?")],
            client_ref: None,
            user_action: None,
            screen: false,
        };
        self.block_on(self.host.send(&self.app, s, input)).unwrap();
        let reqs = self.model.requests.lock().unwrap();
        let first = reqs.get(before).expect("the turn asked the model");
        (first.system.clone(), first.model.clone())
    }

    fn listed(&self, id: &str) -> Option<PresetSummary> {
        let all = self.block_on(self.host.list_presets(&self.app)).unwrap();
        all.into_iter().find(|p| p.reference.id.as_str() == id)
    }
}

#[test]
fn a_session_runs_on_its_own_preset_after_a_restart() {
    let disk = Disk::default();
    let first = start(&disk, memory_config());
    let v1 = first.put(text("mine", 1, "You keep notes.", 1000)).unwrap();
    let s = first.create("mine");
    let (system, model) = first.turn(&s);
    assert!(system.contains("You keep notes."));
    assert_eq!(model, "test:mine");

    let second = start(&disk, memory_config());
    assert_eq!(second.block_on(second.host.recover()), Ok(1));
    assert_eq!(second.open(&s).unwrap().summary.preset, v1);
    let (system, model) = second.turn(&s);
    assert!(system.contains("You keep notes."), "{system}");
    assert_eq!(model, "test:mine");
    assert_eq!(second.listed("mine").unwrap().reference, v1);
    let got = second.host.get_preset(&second.app, &PresetId::from("mine"));
    assert!(second.block_on(got).unwrap().preset.is_some());
    // A new session is made from it too.
    second.create("mine");
    // Another app sees none of it.
    let other = Caller::app("tables", AppKind::FirstParty);
    let all = second.block_on(second.host.list_presets(&other)).unwrap();
    assert!(all.iter().all(|p| p.reference.id.as_str() != "mine"));
}

#[test]
fn versions_go_on_where_they_were_and_a_session_keeps_its_own() {
    let disk = Disk::default();
    let first = start(&disk, memory_config());
    first.put(text("mine", 1, "First.", 1000)).unwrap();
    let old = first.create("mine");
    first.put(text("mine", 2, "Second.", 1000)).unwrap();
    let new = first.create("mine");

    let second = start(&disk, memory_config());
    assert_eq!(second.listed("mine").unwrap().reference.version, 2);
    assert!(second.turn(&old).0.contains("First."));
    assert!(second.turn(&new).0.contains("Second."));
    // The numbers taken before the restart stay taken.
    let Err(HostError::InvalidPreset(d)) = second.put(text("mine", 2, "Again.", 1000)) else {
        panic!("version 2 is taken")
    };
    assert!(d.iter().any(|d| d.path == "version"));
    // The refused text took number 3, as it would have without a restart.
    assert_eq!(
        second
            .put(text("mine", 4, "Fourth.", 1000))
            .unwrap()
            .version,
        4
    );

    let third = start(&disk, memory_config());
    assert_eq!(third.listed("mine").unwrap().reference.version, 4);
    assert!(third.turn(&old).0.contains("First."));
}

#[test]
fn an_invalid_preset_stays_listed_with_what_was_found() {
    let disk = Disk::default();
    let first = start(&disk, memory_config());
    let loose = "id = \"wide\"\nversion = 1\n[persona]\nprompt = \"Hi.\"\n".to_string();
    assert!(matches!(first.put(loose), Err(HostError::InvalidPreset(_))));
    let before = first.listed("wide").unwrap();

    let second = start(&disk, memory_config());
    let after = second.listed("wide").unwrap();
    assert_eq!(after, before);
    assert!(after.diagnostics.iter().any(|d| d.path == "limits.tokens"));
    let made = second
        .host
        .create_session(&second.app, &PresetId::from("wide"), Default::default());
    assert!(matches!(
        second.block_on(made),
        Err(HostError::InvalidPreset(_))
    ));
}

#[test]
fn a_session_whose_preset_is_gone_does_not_run_on_another() {
    let disk = Disk::default();
    let first = start(&disk, memory_config());
    let mine = first.put(text("mine", 1, "You keep notes.", 1000)).unwrap();
    let s = first.create("mine");
    let plain = first.create("test");

    // The logs and rows are kept; the presets are not.
    let lost = Disk {
        store: disk.store.clone(),
        presets: Arc::default(),
    };
    let second = start(&lost, memory_config());
    assert_eq!(second.block_on(second.host.recover()), Ok(1));
    assert_eq!(
        second.open(&s).map(|_| ()),
        Err(HostError::PresetMissing(mine))
    );
    let input = Input {
        content: vec![Block::text("Hi")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    let sent = second.block_on(second.host.send(&second.app, &s, input));
    assert!(matches!(sent, Err(HostError::PresetMissing(_))));
    assert!(second.model.requests.lock().unwrap().is_empty());
    let audit = second.host.activity(&Caller::shell(), None);
    let audit = second.block_on(audit).unwrap();
    let failed: Vec<_> = audit
        .iter()
        .filter(|r| r.kind == "session.recover_failed")
        .collect();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].session, s);
    // The session on a built-in is as it was.
    assert!(second.open(&plain).is_ok());

    // With its preset back, it loads.
    let third = start(&disk, memory_config());
    assert_eq!(third.block_on(third.host.recover()), Ok(2));
    assert!(third.turn(&s).0.contains("You keep notes."));
}

#[test]
fn a_built_in_whose_version_moved_on_runs_on_the_built_in_as_it_is() {
    let disk = Disk::default();
    let first = start(&disk, memory_config());
    let s = first.create("test");
    // As if the session had been made from an earlier version of `test`.
    let mut row = first
        .block_on(disk.store.get_meta(&s))
        .unwrap()
        .expect("the row");
    row.preset.version = 0;
    first.block_on(disk.store.put_meta(&row)).unwrap();

    let second = start(&disk, memory_config());
    assert_eq!(second.block_on(second.host.recover()), Ok(1));
    let (system, model) = second.turn(&s);
    assert!(system.contains("You are a test assistant."));
    assert_eq!(model, "test:scripted");
}

#[test]
fn a_preset_that_no_longer_fits_the_ceiling_runs_no_session() {
    let disk = Disk::default();
    let first = start(&disk, memory_config());
    first.put(text("mine", 1, "You keep notes.", 5000)).unwrap();
    let s = first.create("mine");

    let mut tight = memory_config();
    tight.ceiling.limits.tokens = Some(2000);
    let second = start(&disk, tight);
    assert!(matches!(second.open(&s), Err(HostError::InvalidPreset(_))));
    let listed = second.listed("mine").unwrap();
    assert!(listed.diagnostics.iter().any(|d| d.path == "limits.tokens"));
}

#[test]
fn a_version_the_store_did_not_take_is_not_kept() {
    let disk = Disk::default();
    let rig = start(&disk, memory_config());
    rig.put(text("mine", 1, "First.", 1000)).unwrap();
    disk.presets.down.store(true, SeqCst);
    let put = rig.put(text("mine", 2, "Second.", 1000));
    assert!(matches!(put, Err(HostError::Store(_))), "{put:?}");
    assert_eq!(rig.listed("mine").unwrap().reference.version, 1);
    // The number is free again once the store is back.
    disk.presets.down.store(false, SeqCst);
    assert_eq!(
        rig.put(text("mine", 2, "Second.", 1000)).unwrap().version,
        2
    );
    let kept = rig.block_on(disk.presets.inner.list()).unwrap();
    assert_eq!(kept.len(), 2);
}

#[test]
fn a_store_that_is_down_at_start_is_read_when_it_is_back() {
    let disk = Disk::default();
    let first = start(&disk, memory_config());
    first.put(text("mine", 1, "You keep notes.", 1000)).unwrap();
    let s = first.create("mine");

    let second = start(&disk, memory_config());
    disk.presets.down.store(true, SeqCst);
    assert!(matches!(second.open(&s), Err(HostError::Store(_))));
    let listed = second.block_on(second.host.list_presets(&second.app));
    assert!(matches!(listed, Err(HostError::Store(_))));
    let put = second.put(text("mine", 2, "Second.", 1000));
    assert!(matches!(put, Err(HostError::Store(_))));
    disk.presets.down.store(false, SeqCst);
    assert!(second.turn(&s).0.contains("You keep notes."));
    assert_eq!(
        second
            .put(text("mine", 2, "Second.", 1000))
            .unwrap()
            .version,
        2
    );
}

#[test]
fn an_app_preset_may_not_take_a_built_in_id() {
    let disk = Disk::default();
    let rig = start(&disk, memory_config());
    let Err(HostError::InvalidPreset(d)) = rig.put(text("test", 7, "Mine.", 1000)) else {
        panic!("\"test\" is a built-in")
    };
    assert!(d.iter().any(|d| d.path == "id"), "{d:?}");
    assert!(rig.block_on(disk.presets.inner.list()).unwrap().is_empty());
    // A session on the built-in still runs on it.
    let s = rig.create("test");
    assert!(rig.turn(&s).0.contains("You are a test assistant."));
}

#[test]
fn a_kept_app_preset_with_a_built_in_id_runs_no_session() {
    let disk = Disk::default();
    let first = start(&disk, memory_config());
    let s = first.create("test");
    let made_from = first.open(&s).unwrap().summary.preset;
    // As kept by a host from before built-in ids were refused.
    let old = PresetRecord {
        owner: AppId::from("notes"),
        id: made_from.id.clone(),
        version: made_from.version,
        text: text("test", made_from.version, "Mine.", 1000),
    };
    first.block_on(disk.presets.inner.put(&old)).unwrap();

    let second = start(&disk, memory_config());
    let listed = second
        .block_on(second.host.list_presets(&second.app))
        .unwrap();
    let own = listed.iter().find(|p| p.owner.is_some()).expect("listed");
    assert!(own.diagnostics.iter().any(|d| d.path == "id"));
    // Neither the app's text nor the built-in runs in its place.
    assert!(matches!(second.open(&s), Err(HostError::InvalidPreset(_))));
    assert!(second.model.requests.lock().unwrap().is_empty());
}

#[test]
fn a_lost_version_of_an_app_preset_is_missing_even_when_others_are_kept() {
    let disk = Disk::default();
    let first = start(&disk, memory_config());
    let v1 = first.put(text("mine", 1, "First.", 1000)).unwrap();
    let s = first.create("mine");
    first.put(text("mine", 2, "Second.", 1000)).unwrap();

    // Only version 2 is kept.
    let lost = Disk {
        store: disk.store.clone(),
        presets: Arc::default(),
    };
    let all = first.block_on(disk.presets.inner.list()).unwrap();
    for r in all.iter().filter(|r| r.version == 2) {
        first.block_on(lost.presets.inner.put(r)).unwrap();
    }
    let second = start(&lost, memory_config());
    assert_eq!(
        second.open(&s).map(|_| ()),
        Err(HostError::PresetMissing(v1))
    );
}

#[test]
fn a_session_on_a_built_in_never_runs_on_an_app_version_of_that_name() {
    let disk = Disk::default();
    let first = start(&disk, memory_config());
    let s = first.create("test");
    let made_from = first.open(&s).unwrap().summary.preset;
    // As kept by a host from before built-in ids were refused, under
    // another version than the session's.
    let old = PresetRecord {
        owner: AppId::from("notes"),
        id: made_from.id.clone(),
        version: made_from.version + 1,
        text: text("test", made_from.version + 1, "Mine.", 1000),
    };
    first.block_on(disk.presets.inner.put(&old)).unwrap();

    let second = start(&disk, memory_config());
    assert_eq!(
        second.open(&s).map(|_| ()),
        Err(HostError::PresetMissing(made_from))
    );
    assert!(second.model.requests.lock().unwrap().is_empty());
}

#[test]
fn a_purge_keeps_an_apps_presets_and_removing_the_app_deletes_them() {
    let disk = Disk::default();
    let first = start(&disk, memory_config());
    let (shell, notes) = (Caller::shell(), AppId::from("notes"));
    first.put(text("mine", 1, "You keep notes.", 1000)).unwrap();
    let mine = first.put(text("mine", 2, "You keep lists.", 1000)).unwrap();
    let other = Caller::app("other", AppKind::FirstParty);
    let theirs = text("theirs", 1, "You count.", 1000);
    let theirs = first.block_on(first.host.put_preset(&other, theirs));
    let gone = first.create("mine");

    // A purge deletes the sessions; the app goes on with its presets.
    let purged = first.block_on(first.host.purge(&shell, &notes)).unwrap();
    assert_eq!(purged.sessions, 1);
    assert_eq!(first.open(&gone).map(|_| ()), Err(HostError::NotFound));
    assert_eq!(first.listed("mine").map(|p| p.reference), Some(mine));
    let s = first.create("mine");
    assert!(first.turn(&s).0.contains("You keep lists."));

    // Only the shell removes an app.
    let by_app = first.block_on(first.host.remove_app(&first.app, &notes));
    assert_eq!(by_app, Err(HostError::Unauthorized));
    assert!(first.listed("mine").is_some());
    // With the preset store down the sessions go and the presets stay;
    // the next call removes them.
    disk.presets.down.store(true, SeqCst);
    let down = first.block_on(first.host.remove_app(&shell, &notes));
    assert!(matches!(down, Err(HostError::Store(_))), "{down:?}");
    disk.presets.down.store(false, SeqCst);
    assert_eq!(first.open(&s).map(|_| ()), Err(HostError::NotFound));
    assert!(first.listed("mine").is_some());
    let removed = first.block_on(first.host.remove_app(&shell, &notes));
    assert_eq!(removed.map(|r| r.sessions), Ok(0));
    assert!(first.listed("mine").is_none());
    let mine = PresetId::from("mine");
    let made = first
        .host
        .create_session(&first.app, &mine, Default::default());
    assert_eq!(first.block_on(made), Err(HostError::NotFound));
    // Every version is gone from the store; another app's are not.
    let kept = first.block_on(disk.presets.list()).unwrap();
    let owners: Vec<_> = kept.iter().map(|r| r.owner.as_str()).collect();
    assert_eq!(owners, ["other"]);
    let all = first.block_on(first.host.list_presets(&other)).unwrap();
    assert!(all.iter().any(|p| Ok(&p.reference) == theirs.as_ref()));

    // A restarted host finds none, and the app's versions start again.
    let second = start(&disk, memory_config());
    assert!(second.listed("mine").is_none());
    let again = second.put(text("mine", 1, "You keep books.", 1000));
    assert_eq!(again.map(|r| r.version), Ok(1));
    // Removing an app that has nothing is fine.
    let empty = second.block_on(second.host.remove_app(&shell, &AppId::from("none")));
    assert_eq!(empty.map(|r| r.sessions), Ok(0));
}

#[test]
fn one_version_of_a_preset_is_stored_at_a_time() {
    let disk = Disk::default();
    let rig = start(&disk, memory_config());
    rig.put(text("mine", 1, "One.", 1000)).unwrap();
    // The store takes its time over the next version.
    disk.presets.stuck.store(true, SeqCst);
    let mut slow = rig.host.put_preset(&rig.app, text("mine", 2, "Two.", 1000));
    let mut cx = Context::from_waker(Waker::noop());
    assert!(slow.as_mut().poll(&mut cx).is_pending());
    // Meanwhile another version of it is refused, and nothing is listed.
    let Err(HostError::InvalidPreset(d)) = rig.put(text("mine", 2, "Too.", 1000)) else {
        panic!("one version is written at a time")
    };
    assert!(
        d.iter().any(|d| d.message.contains("being stored")),
        "{d:?}"
    );
    assert_eq!(rig.listed("mine").map(|p| p.reference.version), Some(1));
    // The slow call is given up: its number is free, and it kept nothing.
    drop(slow);
    disk.presets.stuck.store(false, SeqCst);
    let third = rig.put(text("mine", 2, "Three.", 1000));
    assert_eq!(third.map(|r| r.version), Ok(2));
    let kept = rig.block_on(disk.presets.list()).unwrap();
    let texts: Vec<_> = kept.iter().map(|r| (r.version, &r.text)).collect();
    assert_eq!(texts.len(), 2, "{texts:?}");
    assert!(texts[1].1.contains("Three."), "{texts:?}");
}

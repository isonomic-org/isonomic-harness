// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Removing an app whose preset store does not answer: a removal dropped
//! while the store deletes the app's presets leaves the host holding none
//! of them, and the app stores no preset until a removal ends.

#![allow(deprecated)]
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_host::*;
use harness_log::{MemoryStore, StoreError};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

/// A preset store whose `remove` does not answer while `stuck` is set.
#[derive(Default)]
struct Slow {
    inner: MemoryPresets,
    stuck: AtomicBool,
    /// A `remove` was asked for.
    asked: AtomicBool,
    /// A `remove` fails.
    down: AtomicBool,
}

impl PresetStore for Slow {
    fn put<'a>(&'a self, record: &'a PresetRecord) -> BoxFuture<'a, Result<(), StoreError>> {
        self.inner.put(record)
    }
    fn list(&self) -> BoxFuture<'_, Result<Vec<PresetRecord>, StoreError>> {
        self.inner.list()
    }
    fn remove<'a>(&'a self, owner: &'a AppId) -> BoxFuture<'a, Result<(), StoreError>> {
        self.asked.store(true, SeqCst);
        Box::pin(async move {
            let free = |_: &mut Context<'_>| match self.stuck.load(SeqCst) {
                true => Poll::Pending,
                false => Poll::Ready(()),
            };
            std::future::poll_fn(free).await;
            if self.down.load(SeqCst) {
                return Err(StoreError::Backend("not there".into()));
            }
            self.inner.remove(owner).await
        })
    }
}

struct Rig {
    host: Host,
    spawner: Arc<MemorySpawner>,
    presets: Arc<Slow>,
    app: Caller,
    shell: Caller,
}

fn start() -> Rig {
    let clock = Arc::new(ManualClock::new(1_794_646_800_000));
    let spawner = Arc::new(MemorySpawner::new(clock.clone()));
    let presets = Arc::new(Slow::default());
    let deps = Deps {
        store: Arc::new(MemoryStore::default()),
        model: Arc::new(ScriptedModel::default()),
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
        presets: presets.clone(),
        exec: None,
        notifier: None,
        kits: Vec::new(),
        results: std::sync::Arc::new(harness_tools::MemoryResults::new()),
        desktop: None,
    };
    Rig {
        host: Host::new(deps, memory_config()),
        spawner,
        presets,
        app: Caller::app("notes", AppKind::FirstParty),
        shell: Caller::shell(),
    }
}

const NOTES: &str = "id = \"notes\"\nversion = 1\n[persona]\nprompt = \"You take notes.\"\n\
                     [model]\nid = \"test:mine\"\n\
                     [limits]\ntokens = 1000\nsteps = 4\nwall_ms = 1000\n";

impl Rig {
    fn block_on<T>(&self, fut: impl Future<Output = T>) -> T {
        let out = self.spawner.block_on(fut);
        self.spawner.run();
        out
    }

    fn put(&self) -> Result<PresetRef, HostError> {
        self.block_on(self.host.put_preset(&self.app, NOTES.to_owned()))
    }

    fn create(&self) -> Result<SessionId, HostError> {
        let id = PresetId::from("notes");
        let opts = CreateOptions::default();
        self.block_on(self.host.create_session(&self.app, &id, opts))
    }

    fn listed(&self) -> bool {
        let all = self.block_on(self.host.list_presets(&self.app)).unwrap();
        all.iter().any(|p| p.reference.id.as_str() == "notes")
    }

    fn kept(&self) -> usize {
        self.block_on(self.presets.inner.list()).unwrap().len()
    }

    fn remove(&self) -> Result<PurgeReport, HostError> {
        self.block_on(self.host.remove_app(&self.shell, &AppId::from("notes")))
    }

    /// A removal that gets as far as the preset store and is dropped
    /// while the store has not answered.
    fn drop_removal(&self) {
        self.presets.stuck.store(true, SeqCst);
        self.presets.asked.store(false, SeqCst);
        let mut gone = self.host.remove_app(&self.shell, &AppId::from("notes"));
        let mut cx = Context::from_waker(Waker::noop());
        for _ in 0..100 {
            if self.presets.asked.load(SeqCst) {
                break;
            }
            assert!(gone.as_mut().poll(&mut cx).is_pending());
            self.spawner.run();
        }
        assert!(self.presets.asked.load(SeqCst), "the store was asked");
        assert!(gone.as_mut().poll(&mut cx).is_pending());
        drop(gone);
        self.presets.stuck.store(false, SeqCst);
    }
}

fn refused_while_unremoved(r: &Rig) {
    let Err(HostError::InvalidPreset(d)) = r.put() else {
        panic!("no preset is stored until a removal ends")
    };
    assert!(d.iter().any(|d| d.message.contains("did not end")), "{d:?}");
}

#[test]
fn a_removal_dropped_while_the_store_deletes_leaves_the_host_none_of_its_presets() {
    let r = start();
    r.put().unwrap();
    let s = r.create().unwrap();
    r.drop_removal();
    // The store still holds the preset; the host holds none of it, so no
    // session is made on a preset the store may have deleted.
    assert_eq!(r.kept(), 1);
    assert!(!r.listed());
    assert_eq!(r.create(), Err(HostError::NotFound));
    let id = PresetId::from("notes");
    let got = r.block_on(r.host.get_preset(&r.app, &id));
    assert_eq!(got.map(|p| p.reference), Err(HostError::NotFound));
    // Its sessions went with the purge it was part of.
    assert!(r.block_on(r.host.open_session(&r.app, &s)).is_err());
    refused_while_unremoved(&r);
    // The removal made again ends, and then the app starts afresh.
    assert_eq!(r.remove().map(|p| p.sessions), Ok(0));
    assert_eq!(r.kept(), 0);
    assert_eq!(r.put().map(|p| p.version), Ok(1));
    assert!(r.create().is_ok());
}

#[test]
fn a_removal_the_store_fails_keeps_the_presets_and_stores_none_until_one_ends() {
    let r = start();
    r.put().unwrap();
    r.presets.down.store(true, SeqCst);
    let failed = r.remove();
    assert!(matches!(failed, Err(HostError::Store(_))), "{failed:?}");
    // The host keeps what the store did not delete, and makes sessions
    // on it; the app stores nothing more until a removal ends.
    assert!(r.listed());
    assert!(r.create().is_ok());
    refused_while_unremoved(&r);
    r.presets.down.store(false, SeqCst);
    assert_eq!(r.remove().map(|p| p.sessions), Ok(1));
    assert_eq!(r.kept(), 0);
    assert!(!r.listed());
    assert_eq!(r.put().map(|p| p.version), Ok(1));
}

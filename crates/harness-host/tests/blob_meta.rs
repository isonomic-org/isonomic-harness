// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The owner check on an attachment asks the blob store what the blob is,
//! not for its bytes; a store that keeps no separate facts still works
//! through the default, which reads the blob.

#![allow(deprecated)]
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_host::*;
use harness_log::StoreError;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;

/// Memory blobs that count how often the bytes are read; with `own_meta`
/// it answers `meta` itself, else it leaves it to the default.
struct Counting {
    inner: MemoryBlobs,
    gets: AtomicUsize,
    own_meta: bool,
}

impl BlobStore for Counting {
    fn put(
        &self,
        owner: &AppId,
        s: &SessionId,
        media_type: &str,
        bytes: Vec<u8>,
    ) -> BoxFuture<'static, Result<BlobId, StoreError>> {
        self.inner.put(owner, s, media_type, bytes)
    }

    fn get(&self, id: &BlobId) -> BoxFuture<'static, Result<Blob, StoreError>> {
        self.gets.fetch_add(1, SeqCst);
        self.inner.get(id)
    }

    fn meta(&self, id: &BlobId) -> BoxFuture<'static, Result<BlobMeta, StoreError>> {
        if self.own_meta {
            return self.inner.meta(id);
        }
        // What the trait's default does: read the blob.
        let blob = self.get(id);
        Box::pin(async move {
            let b = blob.await?;
            Ok(BlobMeta {
                size: b.bytes.len() as u64,
                owner: b.owner,
                session: b.session,
                media_type: b.media_type,
            })
        })
    }

    fn delete_for(&self, sessions: &[SessionId]) -> BoxFuture<'static, Result<u64, StoreError>> {
        self.inner.delete_for(sessions)
    }
}

/// Send `n` attachments from `app` into a session of `chat`; the result
/// of the send and how often the bytes were read.
fn send_with(own_meta: bool, app: &str) -> (Result<Accepted, HostError>, usize) {
    let blobs = Arc::new(Counting {
        inner: MemoryBlobs::default(),
        gets: AtomicUsize::new(0),
        own_meta,
    });
    let clock = Arc::new(ManualClock::new(1_794_646_800_000));
    let spawner = Arc::new(MemorySpawner::new(clock.clone()));
    let model = Arc::new(ScriptedModel::default());
    let deps = Deps {
        store: Arc::new(harness_log::MemoryStore::new()),
        model: model.clone(),
        clients: Arc::new(MemoryClients::default()),
        scopes: Arc::new(MemoryScopes::default()),
        blobs: blobs.clone(),
        spawner: spawner.clone(),
        clock,
        executor: Arc::new(InProcessExecutor::new(spawner.clone())),
        locale: Arc::new(FixedLocale),
        grants: None,
        files: None,
        skills: None,
        web: Default::default(),
        exec: None,
        notifier: None,
        kits: Vec::new(),
        results: std::sync::Arc::new(harness_tools::MemoryResults::new()),
        presets: Arc::new(harness_host::MemoryPresets::default()),
        desktop: None,
    };
    let host = Host::new(deps, memory_config());
    let chat = Caller::app("chat", AppKind::FirstParty);
    let made = host.create_session(&chat, &PresetId::from("test"), CreateOptions::default());
    let s = spawner.block_on(made).unwrap();
    let owner = AppId::from(app);
    let mut content = vec![Block::text("Look at these.")];
    for n in 0..3u8 {
        let put = blobs.put(&owner, &s, "image/png", vec![n; 1024]);
        let blob = spawner.block_on(put).unwrap();
        content.push(Block::Attachment(Attachment {
            blob,
            name: format!("picture-{n}.png"),
            media_type: "image/png".into(),
            bytes: 1024,
            text: None,
            width: None,
            height: None,
        }));
    }
    model.text("Seen.");
    model.text("Pictures");
    let input = Input {
        content,
        client_ref: None,
        user_action: None,
        screen: false,
    };
    let r = spawner.block_on(host.send(&chat, &s, input));
    (r, blobs.gets.load(SeqCst))
}

#[test]
fn the_owner_check_does_not_read_the_bytes() {
    let (r, gets) = send_with(true, "chat");
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(gets, 0);
    // Another app's blob is still refused, still without reading it.
    let (r, gets) = send_with(true, "notes");
    assert_eq!(r.err(), Some(HostError::NotFound));
    assert_eq!(gets, 0);
}

#[test]
fn a_store_without_its_own_meta_still_checks_the_owner() {
    let (r, gets) = send_with(false, "chat");
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(gets, 3);
    let (r, _) = send_with(false, "notes");
    assert_eq!(r.err(), Some(HostError::NotFound));
}

/// A store that leaves `meta` to the trait's default.
struct Plain(MemoryBlobs);

impl BlobStore for Plain {
    fn put(
        &self,
        owner: &AppId,
        s: &SessionId,
        media_type: &str,
        bytes: Vec<u8>,
    ) -> BoxFuture<'static, Result<BlobId, StoreError>> {
        self.0.put(owner, s, media_type, bytes)
    }

    fn get(&self, id: &BlobId) -> BoxFuture<'static, Result<Blob, StoreError>> {
        self.0.get(id)
    }

    fn delete_for(&self, sessions: &[SessionId]) -> BoxFuture<'static, Result<u64, StoreError>> {
        self.0.delete_for(sessions)
    }
}

#[test]
fn the_default_meta_reads_the_blob_once_for_its_facts() {
    let store = Plain(MemoryBlobs::default());
    let spawner = MemorySpawner::new(Arc::new(ManualClock::new(0)));
    let (app, s) = (AppId::from("chat"), SessionId::from("ses_1"));
    let id = spawner.block_on(store.put(&app, &s, "text/plain", b"hello".to_vec()));
    let meta = spawner.block_on(store.meta(&id.unwrap())).unwrap();
    let want = BlobMeta {
        owner: app,
        session: s,
        media_type: "text/plain".into(),
        size: 5,
    };
    assert_eq!(meta, want);
    let missing = spawner.block_on(store.meta(&BlobId::new("blb_none")));
    assert!(missing.is_err());
}

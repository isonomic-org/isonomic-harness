// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The SQL store on a real database: it passes the memory contract,
//! keeps memories across a reopen, refuses a short salt, reports a
//! failing database without quoting the text, and never reuses an id.

use harness_core::MemoryId;
use harness_memory::contract::{run, wait};
use harness_memory::sql::{Salts, SqlConnection, SqlDatabase, SqlMemoryStore, SqlValue};
use harness_memory::*;
use rusqlite::types::{Value as Raw, ValueRef};
use rusqlite::Connection;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// The database over one connection.
struct Db(Mutex<Connection>);

impl Db {
    fn memory() -> Arc<Self> {
        Arc::new(Db(Mutex::new(Connection::open_in_memory().unwrap())))
    }

    fn file(path: &std::path::Path) -> Arc<Self> {
        Arc::new(Db(Mutex::new(Connection::open(path).unwrap())))
    }
}

struct Conn<'a>(&'a Connection);

fn raw(params: &[SqlValue]) -> Vec<Raw> {
    params
        .iter()
        .map(|p| match p {
            SqlValue::Null => Raw::Null,
            SqlValue::Integer(n) => Raw::Integer(*n),
            SqlValue::Text(t) => Raw::Text(t.clone()),
            SqlValue::Blob(b) => Raw::Blob(b.clone()),
        })
        .collect()
}

impl SqlConnection for Conn<'_> {
    fn execute(&mut self, sql: &str, params: &[SqlValue]) -> Result<u64, String> {
        let p = raw(params);
        self.0
            .execute(sql, rusqlite::params_from_iter(p.iter()))
            .map(|n| n as u64)
            .map_err(|e| e.to_string())
    }

    fn query(&mut self, sql: &str, params: &[SqlValue]) -> Result<Vec<Vec<SqlValue>>, String> {
        let p = raw(params);
        let mut stmt = self.0.prepare(sql).map_err(|e| e.to_string())?;
        let columns = stmt.column_count();
        let mut rows = stmt
            .query(rusqlite::params_from_iter(p.iter()))
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let mut values = Vec::with_capacity(columns);
            for i in 0..columns {
                let v = row.get_ref(i).map_err(|e| e.to_string())?;
                values.push(match v {
                    ValueRef::Null => SqlValue::Null,
                    ValueRef::Integer(n) => SqlValue::Integer(n),
                    ValueRef::Real(f) => SqlValue::Integer(f as i64),
                    ValueRef::Text(t) => SqlValue::Text(String::from_utf8_lossy(t).into_owned()),
                    ValueRef::Blob(b) => SqlValue::Blob(b.to_vec()),
                });
            }
            out.push(values);
        }
        Ok(out)
    }
}

impl SqlDatabase for Db {
    fn transaction(
        &self,
        work: &mut dyn FnMut(&mut dyn SqlConnection) -> Result<(), String>,
    ) -> Result<(), String> {
        let c = self.0.lock().unwrap();
        c.execute_batch("BEGIN IMMEDIATE")
            .map_err(|e| e.to_string())?;
        match work(&mut Conn(&c)) {
            Ok(()) => c.execute_batch("COMMIT").map_err(|e| e.to_string()),
            Err(e) => {
                let _ = c.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }
}

/// Salts from a counter: 16 bytes, the same every run. For tests only;
/// the engine draws each salt from a secure random source.
#[derive(Default)]
struct Counted(AtomicU64);

impl Salts for Counted {
    fn salt(&self) -> Vec<u8> {
        let n = self.0.fetch_add(1, Ordering::SeqCst) + 1;
        let mut s = n.to_le_bytes().to_vec();
        s.extend_from_slice(&(!n).to_le_bytes());
        s
    }
}

fn store(db: Arc<dyn SqlDatabase>) -> SqlMemoryStore {
    SqlMemoryStore::open(db, Arc::new(Counted::default())).expect("the store opens")
}

#[test]
fn the_sql_store_passes_the_contract() {
    run(|| store(Db::memory()));
}

#[test]
fn memories_survive_a_reopen() {
    let dir = std::env::temp_dir().join(format!(
        "harness-memory-sql-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("registry.db");
    let saved = {
        let s = store(Db::file(&path));
        let mut w = Write::new(Place::app("chat", Some("work")), "Prefers tea.", 5);
        w.kind = MemoryKind::Preference;
        let saved = wait(s.save(w)).unwrap().memory;
        wait(s.pin(&saved.reference.id, true)).unwrap();
        saved
    };
    let s = store(Db::file(&path));
    let got = wait(s.get(&saved.reference)).expect("the memory is still there");
    assert_eq!(got.text, "Prefers tea.");
    assert_eq!(got.kind, MemoryKind::Preference);
    assert_eq!(got.place, Place::app("chat", Some("work")));
    assert!(got.pinned);
    let got = wait(s.resolve(&saved.reference)).unwrap();
    assert_eq!(got.text(), Some("Prefers tea."));
    // The next memory takes the next id.
    let next = wait(s.save(Write::new(Place::user(), "Walks.", 6)))
        .unwrap()
        .memory;
    assert_ne!(next.reference.id, saved.reference.id);
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

struct Short;

impl Salts for Short {
    fn salt(&self) -> Vec<u8> {
        vec![1, 2, 3]
    }
}

#[test]
fn a_short_salt_is_refused() {
    let s = SqlMemoryStore::open(Db::memory(), Arc::new(Short)).unwrap();
    let err = wait(s.save(Write::new(Place::user(), "Has a dog.", 1))).unwrap_err();
    assert_eq!(err.code, errors::BACKEND);
    assert!(wait(s.list(&Place::user())).is_empty());
}

/// A database whose every transaction fails, after the tables exist.
struct Broken(Arc<Db>, std::sync::atomic::AtomicBool);

impl SqlDatabase for Broken {
    fn transaction(
        &self,
        work: &mut dyn FnMut(&mut dyn SqlConnection) -> Result<(), String>,
    ) -> Result<(), String> {
        if self.1.load(Ordering::SeqCst) {
            return Err("disk I/O error".into());
        }
        self.0.transaction(work)
    }
}

#[test]
fn a_failing_database_is_a_backend_error_that_quotes_nothing() {
    let db = Arc::new(Broken(Db::memory(), Default::default()));
    let s = store(db.clone());
    let kept = wait(s.save(Write::new(Place::user(), "Takes the bus.", 1)))
        .unwrap()
        .memory;
    db.1.store(true, Ordering::SeqCst);
    let text = "My secret plan is in the drawer.";
    let err = wait(s.save(Write::new(Place::user(), text, 2))).unwrap_err();
    assert_eq!(err.code, errors::BACKEND);
    assert!(!err.message.contains("secret plan"), "{}", err.message);
    assert!(!err.message.contains("bus"), "{}", err.message);
    assert_eq!(wait(s.get(&kept.reference)), None);
    assert!(wait(s.list(&Place::user())).is_empty());
    assert!(wait(s.search("bus", &[Place::user()], 5)).is_empty());
    assert!(wait(s.revisions(&kept.reference.id)).is_empty());
    let resolved = wait(s.resolve(&kept.reference));
    assert_eq!(resolved.map_err(|e| e.code), Err(errors::BACKEND));
    let pin = wait(s.pin(&kept.reference.id, true)).unwrap_err();
    assert_eq!(pin.code, errors::BACKEND);
    let del = wait(s.delete(&kept.reference.id)).unwrap_err();
    assert_eq!(del.code, errors::BACKEND);
    db.1.store(false, Ordering::SeqCst);
    assert_eq!(wait(s.list(&Place::user())).len(), 1);
}

#[test]
fn an_id_is_never_used_again_after_a_delete() {
    let s = store(Db::memory());
    let one = wait(s.save(Write::new(Place::user(), "One.", 1)))
        .unwrap()
        .memory;
    let two = wait(s.save(Write::new(Place::user(), "Two.", 2)))
        .unwrap()
        .memory;
    wait(s.delete(&two.reference.id)).unwrap();
    let three = wait(s.save(Write::new(Place::user(), "Three.", 3)))
        .unwrap()
        .memory;
    assert_eq!(one.reference.id, MemoryId::from("m_1"));
    assert_eq!(three.reference.id, MemoryId::from("m_3"));
    assert_eq!(wait(s.resolve(&two.reference)), Ok(Resolved::Deleted));
}

#[test]
fn a_full_shelf_is_saved_quickly() {
    let s = store(Db::memory());
    let t0 = std::time::Instant::now();
    for n in 0..ENTRIES_MAX {
        let w = Write::new(Place::app("chat", None), format!("Fact {n}."), n as u64);
        wait(s.save(w)).unwrap();
    }
    assert_eq!(wait(s.list(&Place::app("chat", None))).len(), ENTRIES_MAX);
    let took = t0.elapsed();
    assert!(took.as_secs() < 30, "{took:?} for {ENTRIES_MAX} saves");
}

#[test]
fn opening_twice_keeps_the_tables() {
    let db = Db::memory();
    let s = store(db.clone());
    wait(s.save(Write::new(Place::user(), "Reads at night.", 1))).unwrap();
    let again = store(db);
    assert_eq!(wait(again.list(&Place::user())).len(), 1);
}

#[test]
fn the_persons_pause_outlasts_a_reopen() {
    let db = Db::memory();
    let s = store(db.clone());
    wait(s.pause(true)).unwrap();
    let app = harness_core::AppId::from("chat");
    assert!(store(db.clone()).switches(&app).paused);
    wait(s.pause(false)).unwrap();
    assert!(!store(db).switches(&app).paused);
}

/// The tables as the first version wrote them: no `used`, no `tainted`,
/// no settings.
const FIRST_VERSION: &str = "
CREATE TABLE memories (id INTEGER PRIMARY KEY AUTOINCREMENT, scope TEXT NOT NULL,
    owner TEXT NOT NULL, container TEXT, pinned INTEGER NOT NULL DEFAULT 0,
    uses INTEGER NOT NULL DEFAULT 0, current INTEGER NOT NULL);
CREATE TABLE memory_revisions (memory INTEGER NOT NULL, revision INTEGER NOT NULL,
    text TEXT NOT NULL, folded TEXT NOT NULL, norm TEXT NOT NULL, salt BLOB NOT NULL,
    hash TEXT NOT NULL, kind TEXT NOT NULL, sensitive INTEGER NOT NULL,
    origin TEXT NOT NULL, source_session TEXT, source_seq INTEGER, at INTEGER NOT NULL,
    PRIMARY KEY (memory, revision));
INSERT INTO memories (id, scope, owner, container, pinned, uses, current)
    VALUES (1, 'user', '', NULL, 0, 2, 1);
INSERT INTO memory_revisions VALUES (1, 1, 'Prefers tea.', 'prefers tea', 'prefers tea',
    X'0102030405060708090a0b0c0d0e0f10', 'h', 'fact', 0, 'person', NULL, NULL, 5);
";

#[test]
fn an_older_database_gains_the_new_columns_and_keeps_its_memories() {
    let db = Db::memory();
    db.0.lock().unwrap().execute_batch(FIRST_VERSION).unwrap();
    let s = store(db.clone());
    let kept = wait(s.list(&Place::user()));
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(kept[0].text, "Prefers tea.");
    assert!(!kept[0].tainted);
    // The new columns are written and read.
    let mut w = Write::new(Place::agent_of("chat", "mem"), "Tests live here.", 6);
    w.tainted = true;
    let note = wait(s.save(w)).unwrap().memory;
    wait(s.touch(std::slice::from_ref(&note.reference.id), 9));
    let got = wait(s.list(&Place::agent_of("chat", "mem")));
    assert!(got[0].tainted && got[0].used == 9, "{got:?}");
    let version: i64 =
        db.0.lock()
            .unwrap()
            .query_row(
                "SELECT value FROM memory_settings WHERE name = 'schema'",
                [],
                |r| r.get(0),
            )
            .unwrap();
    assert_eq!(version, harness_memory::sql::SCHEMA_VERSION);
    // Opening it again changes nothing.
    assert_eq!(wait(store(db).list(&Place::user())).len(), 1);
}

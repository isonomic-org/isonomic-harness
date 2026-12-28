// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`SqlMemoryStore`]: the memory store and resolver over a SQL
//! records database. The crate does no I/O: the engine hands the
//! database in as an [`SqlDatabase`] over its own registry database, and
//! a secure source of salts as [`Salts`]. The store writes its two tables
//! ([`SCHEMA`]) and keeps every rule of the contract, each save in one
//! transaction.
//!
//! A memory's public id is `mem_` and its row number, at least four
//! digits; row numbers are never used again after a delete, so a
//! reference left in a log never names another memory.

mod rows;

use crate::*;
use harness_core::future::ready;
use rows::{get_int, get_opt_text, get_text, row};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// One value bound to, or read from, a statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SqlValue {
    /// `NULL`.
    Null,
    /// A whole number.
    Integer(i64),
    /// Text.
    Text(String),
    /// Bytes.
    Blob(Vec<u8>),
}

/// A connection inside one transaction. Statements take positional
/// parameters, `?1` on. A failure is a sentence for the engine's own log.
pub trait SqlConnection {
    /// Run one statement; the number of rows it changed.
    fn execute(&mut self, sql: &str, params: &[SqlValue]) -> Result<u64, String>;
    /// Run one query; its rows, each with its columns in order.
    fn query(&mut self, sql: &str, params: &[SqlValue]) -> Result<Vec<Vec<SqlValue>>, String>;
}

/// The database the store keeps its tables in. The engine implements it
/// over its registry database.
pub trait SqlDatabase: Send + Sync {
    /// Run `work` in one write transaction (`BEGIN IMMEDIATE`): commit it
    /// when `work` returns `Ok`, roll it back when it returns `Err`, and
    /// answer `Err` when the transaction itself fails.
    fn transaction(
        &self,
        work: &mut dyn FnMut(&mut dyn SqlConnection) -> Result<(), String>,
    ) -> Result<(), String>;
}

/// Where each revision's salt comes from.
pub trait Salts: Send + Sync {
    /// A new salt: at least 16 bytes from a secure random source. A
    /// shorter one is refused and nothing is saved.
    fn salt(&self) -> Vec<u8>;
}

/// The tables and indexes, created when missing.
pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS memories (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    scope TEXT NOT NULL,
    owner TEXT NOT NULL,
    container TEXT,
    pinned INTEGER NOT NULL DEFAULT 0,
    uses INTEGER NOT NULL DEFAULT 0,
    used INTEGER NOT NULL DEFAULT 0,
    current INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS memories_place ON memories (scope, owner, container);
CREATE TABLE IF NOT EXISTS memory_revisions (
    memory INTEGER NOT NULL,
    revision INTEGER NOT NULL,
    text TEXT NOT NULL,
    folded TEXT NOT NULL,
    norm TEXT NOT NULL,
    salt BLOB NOT NULL,
    hash TEXT NOT NULL,
    kind TEXT NOT NULL,
    sensitive INTEGER NOT NULL,
    origin TEXT NOT NULL,
    source_session TEXT,
    source_seq INTEGER,
    at INTEGER NOT NULL,
    tainted INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (memory, revision)
);
CREATE INDEX IF NOT EXISTS memory_revisions_norm ON memory_revisions (norm);
";

/// The shortest salt the store takes, in bytes.
const MIN_SALT: usize = 16;

/// The columns every read gives, in [`row`]'s order.
const COLUMNS: &str = "m.id, m.scope, m.owner, m.container, m.pinned, m.uses, \
     r.revision, r.text, r.salt, r.hash, r.kind, r.sensitive, r.origin, \
     r.source_session, r.source_seq, r.at, m.used, r.tainted";

/// Memories with their current revision.
const CURRENT: &str = "FROM memories m JOIN memory_revisions r \
     ON r.memory = m.id AND r.revision = m.current";

/// Memories with any kept revision.
const ANY: &str = "FROM memories m JOIN memory_revisions r ON r.memory = m.id";

/// The memory store over a SQL records database.
pub struct SqlMemoryStore {
    db: Arc<dyn SqlDatabase>,
    salts: Arc<dyn Salts>,
    /// The person paused memory everywhere (the engine keeps the other
    /// switches).
    paused: AtomicBool,
}

/// Why a transaction's work stopped.
pub(crate) enum Fail {
    /// A rule refused the call: answered as it is.
    Refused(MemoryError),
    /// The database failed, or gave a row the store did not write.
    Backend,
}

impl From<String> for Fail {
    fn from(_: String) -> Self {
        Fail::Backend
    }
}

pub(crate) type Work<T> = Result<T, Fail>;

fn backend() -> MemoryError {
    let msg = "The memory store could not reach its database; nothing was changed.";
    MemoryError::new(errors::BACKEND, msg)
}

fn not_found(id: &MemoryId) -> MemoryError {
    MemoryError::new(errors::NOT_FOUND, format!("There is no memory {id}."))
}

fn scope_name(scope: &MemoryScope) -> Option<&'static str> {
    match scope {
        MemoryScope::User => Some("user"),
        MemoryScope::App => Some("app"),
        MemoryScope::Agent => Some("agent"),
        _ => None,
    }
}

/// The place's scope name, when a memory can live there.
fn valid(place: &Place) -> Result<&'static str, MemoryError> {
    let ok = match place.scope {
        MemoryScope::User => place.owner.is_empty() && place.container.is_none(),
        MemoryScope::App => !place.owner.is_empty(),
        MemoryScope::Agent => !place.owner.is_empty() && place.container.is_none(),
        _ => false,
    };
    match scope_name(&place.scope) {
        Some(name) if ok => Ok(name),
        _ => {
            let msg = "A memory is the user's, one app's (in a container or not) or one agent's.";
            Err(MemoryError::new(errors::BAD_PLACE, msg))
        }
    }
}

/// The row number of a public id; `None` for an id the store never gave.
fn row_id(id: &MemoryId) -> Option<i64> {
    let n: i64 = id.as_str().strip_prefix("m_")?.parse().ok()?;
    (n > 0 && public_id(n) == *id).then_some(n)
}

pub(crate) fn public_id(n: i64) -> MemoryId {
    MemoryId::new(format!("m_{n}"))
}

fn text(v: &str) -> SqlValue {
    SqlValue::Text(v.to_owned())
}

fn int(v: impl TryInto<i64>) -> SqlValue {
    SqlValue::Integer(v.try_into().unwrap_or(i64::MAX))
}

fn opt_text(v: Option<&str>) -> SqlValue {
    v.map_or(SqlValue::Null, text)
}

fn rows(c: &mut dyn SqlConnection, sql: &str, params: &[SqlValue]) -> Work<Vec<(Memory, Vec<u8>)>> {
    c.query(sql, params)?.iter().map(|r| row(r)).collect()
}

/// The place filter for `place` on `m`, with its parameters added.
fn holds(place: &Place, params: &mut Vec<SqlValue>) -> Option<String> {
    let scope = scope_name(&place.scope)?;
    params.push(text(scope));
    params.push(text(&place.owner));
    let (s, o) = (params.len() - 1, params.len());
    Some(match &place.container {
        Some(c) => {
            params.push(text(c));
            format!(
                "(m.scope = ?{s} AND m.owner = ?{o} AND m.container = ?{})",
                params.len()
            )
        }
        None => format!("(m.scope = ?{s} AND m.owner = ?{o})"),
    })
}

impl SqlMemoryStore {
    /// The store over `db`, its tables created when missing. Opening the
    /// same database again keeps what it holds.
    pub fn open(db: Arc<dyn SqlDatabase>, salts: Arc<dyn Salts>) -> Result<Self, MemoryError> {
        let store = Self {
            db,
            salts,
            paused: AtomicBool::new(false),
        };
        store.tx(|c| {
            for statement in SCHEMA.split(';').map(str::trim).filter(|s| !s.is_empty()) {
                c.execute(statement, &[])?;
            }
            Ok(())
        })?;
        Ok(store)
    }

    /// Run `work` in one transaction: a refusal rolls it back and is
    /// answered as it is; any other failure is [`errors::BACKEND`].
    fn tx<T>(
        &self,
        mut work: impl FnMut(&mut dyn SqlConnection) -> Work<T>,
    ) -> Result<T, MemoryError> {
        let mut out: Option<Work<T>> = None;
        let done = self.db.transaction(&mut |c| {
            let r = work(c);
            let failed = r.is_err();
            out = Some(r);
            if failed {
                Err("the work was refused".into())
            } else {
                Ok(())
            }
        });
        match (out, done) {
            (Some(Err(Fail::Refused(e))), _) => Err(e),
            (Some(Ok(v)), Ok(())) => Ok(v),
            _ => Err(backend()),
        }
    }

    fn read<T: Default>(&self, work: impl FnMut(&mut dyn SqlConnection) -> Work<T>) -> T {
        self.tx(work).unwrap_or_default()
    }

    /// The kept revision a reference names, with its salt.
    fn kept(c: &mut dyn SqlConnection, reference: &MemoryRef) -> Work<Option<(Memory, Vec<u8>)>> {
        let Some(n) = row_id(&reference.id) else {
            return Ok(None);
        };
        let sql = format!("SELECT {COLUMNS} {ANY} WHERE m.id = ?1 AND r.revision = ?2");
        let found = rows(c, &sql, &[int(n), int(reference.revision)])?;
        Ok(found.into_iter().next())
    }

    fn current(c: &mut dyn SqlConnection, n: i64) -> Work<Memory> {
        let sql = format!("SELECT {COLUMNS} {CURRENT} WHERE m.id = ?1");
        let found = rows(c, &sql, &[int(n)])?;
        found
            .into_iter()
            .next()
            .map(|(m, _)| m)
            .ok_or(Fail::Backend)
    }

    fn save_in(c: &mut dyn SqlConnection, write: &Write, scope: &str, salt: &[u8]) -> Work<Saved> {
        let container = write.place.container.as_deref();
        let target = match &write.replaces {
            Some(id) => {
                let refused = || Fail::Refused(not_found(id));
                let n = row_id(id).ok_or_else(refused)?;
                let sql = "SELECT scope, owner, container FROM memories WHERE id = ?1";
                let found = c.query(sql, &[int(n)])?;
                let r = found.first().ok_or_else(refused)?;
                let same = r.len() == 3
                    && get_text(&r[0])? == scope
                    && get_text(&r[1])? == write.place.owner
                    && get_opt_text(&r[2])?.as_deref() == container;
                if !same {
                    let msg = "A revision stays where its memory is.";
                    return Err(Fail::Refused(MemoryError::new(errors::OTHER_PLACE, msg)));
                }
                Some(n)
            }
            None => {
                let sql = format!(
                    "SELECT m.id {CURRENT} WHERE m.scope = ?1 AND m.owner = ?2 \
                     AND m.container IS ?3 AND r.norm = ?4 ORDER BY m.id LIMIT 1"
                );
                let params = [
                    text(scope),
                    text(&write.place.owner),
                    opt_text(container),
                    text(&normalized(&write.text)),
                ];
                let found = c.query(&sql, &params)?;
                match found.first().and_then(|r| r.first()) {
                    Some(v) => Some(get_int(v)?),
                    None => None,
                }
            }
        };
        let (n, number, op) = match target {
            Some(n) => {
                let found = c.query("SELECT current FROM memories WHERE id = ?1", &[int(n)])?;
                let v = found.first().and_then(|r| r.first()).ok_or(Fail::Backend)?;
                (n, get_int(v)? + 1, MemoryOp::Revised)
            }
            None => {
                let sql = "INSERT INTO memories (scope, owner, container, pinned, uses, used, \
                           current) VALUES (?1, ?2, ?3, 0, 0, ?4, 1)";
                c.execute(
                    sql,
                    &[
                        text(scope),
                        text(&write.place.owner),
                        opt_text(container),
                        int(write.at),
                    ],
                )?;
                let found = c.query("SELECT last_insert_rowid()", &[])?;
                let v = found.first().and_then(|r| r.first()).ok_or(Fail::Backend)?;
                (get_int(v)?, 1, MemoryOp::Created)
            }
        };
        let hash = salted_hash(salt, &write.text);
        let source = write.source.as_ref();
        let sql = "INSERT INTO memory_revisions (memory, revision, text, folded, norm, salt, \
                   hash, kind, sensitive, origin, source_session, source_seq, at, tainted) \
                   VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)";
        let params = [
            int(n),
            int(number),
            text(&write.text),
            text(&write.text.to_lowercase()),
            text(&normalized(&write.text)),
            SqlValue::Blob(salt.to_vec()),
            text(&hash),
            text(write.kind.as_str()),
            int(i64::from(write.sensitive)),
            text(write.origin.as_str()),
            opt_text(source.map(|s| s.session.as_str())),
            source.map_or(SqlValue::Null, |s| int(s.seq)),
            int(write.at),
            int(i64::from(write.tainted)),
        ];
        c.execute(sql, &params)?;
        c.execute(
            "UPDATE memories SET current = ?2 WHERE id = ?1",
            &[int(n), int(number)],
        )?;
        // Only the latest revisions are kept; an older one goes with its salt.
        let oldest = number - REVISIONS_KEPT as i64;
        let sql = "DELETE FROM memory_revisions WHERE memory = ?1 AND revision <= ?2";
        c.execute(sql, &[int(n), int(oldest)])?;
        let memory = Self::current(c, n)?;
        Ok(Saved { op, memory })
    }
}

impl MemoryStore for SqlMemoryStore {
    fn save(&self, write: Write) -> BoxFuture<'_, Result<Saved, MemoryError>> {
        let checked = check_text(&write.text).and_then(|()| valid(&write.place));
        let scope = match checked {
            Ok(scope) => scope,
            Err(e) => return ready(Err(e)),
        };
        let salt = self.salts.salt();
        if salt.len() < MIN_SALT {
            return ready(Err(backend()));
        }
        ready(self.tx(|c| Self::save_in(c, &write, scope, &salt)))
    }

    fn get<'a>(&'a self, reference: &'a MemoryRef) -> BoxFuture<'a, Option<Memory>> {
        let found = self.read(|c| Self::kept(c, reference));
        ready(found.map(|(m, _)| m).filter(|m| m.reference == *reference))
    }

    fn revisions<'a>(&'a self, id: &'a MemoryId) -> BoxFuture<'a, Vec<Memory>> {
        let Some(n) = row_id(id) else {
            return ready(Vec::new());
        };
        let sql = format!("SELECT {COLUMNS} {ANY} WHERE m.id = ?1 ORDER BY r.revision");
        let all = self.read(|c| rows(c, &sql, &[int(n)]));
        ready(all.into_iter().map(|(m, _)| m).collect())
    }

    fn search<'a>(
        &'a self,
        query: &'a str,
        places: &'a [Place],
        limit: usize,
    ) -> BoxFuture<'a, Vec<Memory>> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut params = Vec::new();
        let filters: Vec<String> = places
            .iter()
            .filter_map(|p| holds(p, &mut params))
            .collect();
        if words.is_empty() || filters.is_empty() || limit == 0 {
            return ready(Vec::new());
        }
        let mut sql = format!(
            "SELECT {COLUMNS} {CURRENT} WHERE ({})",
            filters.join(" OR ")
        );
        for w in words {
            params.push(SqlValue::Text(w));
            sql.push_str(&format!(" AND instr(r.folded, ?{}) > 0", params.len()));
        }
        params.push(int(limit));
        // The most recent revision first; of two at once, the newer memory.
        sql.push_str(&format!(
            " ORDER BY r.at DESC, m.id DESC LIMIT ?{}",
            params.len()
        ));
        let found = self.read(|c| rows(c, &sql, &params));
        ready(found.into_iter().map(|(m, _)| m).collect())
    }

    fn list<'a>(&'a self, place: &'a Place) -> BoxFuture<'a, Vec<Memory>> {
        let mut params = Vec::new();
        let Some(filter) = holds(place, &mut params) else {
            return ready(Vec::new());
        };
        let sql = format!("SELECT {COLUMNS} {CURRENT} WHERE {filter} ORDER BY m.id");
        let found = self.read(|c| rows(c, &sql, &params));
        ready(found.into_iter().map(|(m, _)| m).collect())
    }

    fn delete<'a>(&'a self, id: &'a MemoryId) -> BoxFuture<'a, Result<MemoryRef, MemoryError>> {
        let Some(n) = row_id(id) else {
            return ready(Err(not_found(id)));
        };
        ready(self.tx(|c| {
            let sql = format!("SELECT {COLUMNS} {CURRENT} WHERE m.id = ?1");
            let found = rows(c, &sql, &[int(n)])?;
            let (current, _) = found
                .into_iter()
                .next()
                .ok_or_else(|| Fail::Refused(not_found(id)))?;
            // Every revision goes, and its salt with it.
            c.execute("DELETE FROM memory_revisions WHERE memory = ?1", &[int(n)])?;
            c.execute("DELETE FROM memories WHERE id = ?1", &[int(n)])?;
            Ok(current.reference)
        }))
    }

    fn pin<'a>(&'a self, id: &'a MemoryId, pinned: bool) -> BoxFuture<'a, Result<(), MemoryError>> {
        let Some(n) = row_id(id) else {
            return ready(Err(not_found(id)));
        };
        ready(self.tx(|c| {
            let sql = "UPDATE memories SET pinned = ?2 WHERE id = ?1";
            match c.execute(sql, &[int(n), int(i64::from(pinned))])? {
                0 => Err(Fail::Refused(not_found(id))),
                _ => Ok(()),
            }
        }))
    }

    fn used<'a>(&'a self, ids: &'a [MemoryId]) -> BoxFuture<'a, ()> {
        self.count_uses(ids, None)
    }

    fn touch<'a>(&'a self, ids: &'a [MemoryId], now: Millis) -> BoxFuture<'a, ()> {
        self.count_uses(ids, Some(now))
    }
}

impl SqlMemoryStore {
    /// One use of each of `ids`, and when, if `now` is given.
    fn count_uses(&self, ids: &[MemoryId], now: Option<Millis>) -> BoxFuture<'_, ()> {
        let mut rows: Vec<i64> = ids.iter().filter_map(row_id).collect();
        rows.sort_unstable();
        rows.dedup();
        if !rows.is_empty() {
            // A failure loses the count of these uses only.
            let _ = self.tx(|c| {
                for n in &rows {
                    match now {
                        Some(now) => c.execute(
                            "UPDATE memories SET uses = uses + 1, used = ?2 WHERE id = ?1",
                            &[int(*n), int(now)],
                        )?,
                        None => c.execute(
                            "UPDATE memories SET uses = uses + 1 WHERE id = ?1",
                            &[int(*n)],
                        )?,
                    };
                }
                Ok(())
            });
        }
        ready(())
    }
}

impl MemoryResolver for SqlMemoryStore {
    fn resolve<'a>(
        &'a self,
        reference: &'a MemoryRef,
    ) -> BoxFuture<'a, Result<Resolved, MemoryError>> {
        ready(match self.tx(|c| Self::kept(c, reference)) {
            Ok(Some((m, salt))) => checked(reference, &salt, &m.text, m.at),
            Ok(None) => Ok(Resolved::Deleted),
            Err(e) => Err(e),
        })
    }

    fn switches(&self, _: &AppId) -> Switches {
        Switches {
            paused: self.paused.load(Ordering::SeqCst),
            ..Switches::default()
        }
    }

    fn pause<'a>(&'a self, paused: bool) -> BoxFuture<'a, ()> {
        self.paused.store(paused, Ordering::SeqCst);
        ready(())
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The SQL store's tables and how an older database is brought up to
//! them, and the one switch the store keeps: the person's pause.
//!
//! The schema has a version, kept in `memory_settings` under `schema`.
//! A database written before the version was kept is version 1: its
//! tables lack the columns [`ADDED`] lists, which are added when missing
//! (checked by name, so a half-migrated database is finished, never
//! failed). The registry database is SQLite: the column check reads
//! `pragma_table_info`.

use super::{int, text, Work};
use super::{SqlConnection, SqlValue};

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
CREATE TABLE IF NOT EXISTS memory_settings (
    name TEXT PRIMARY KEY,
    value INTEGER NOT NULL
);
";

/// The version [`SCHEMA`] is.
pub const SCHEMA_VERSION: i64 = 2;

/// The columns version 2 added: table, column, declaration.
const ADDED: [(&str, &str, &str); 2] = [
    ("memories", "used", "INTEGER NOT NULL DEFAULT 0"),
    ("memory_revisions", "tainted", "INTEGER NOT NULL DEFAULT 0"),
];

const SCHEMA_KEY: &str = "schema";
const PAUSED_KEY: &str = "paused";

/// Create what is missing and bring an older database up to
/// [`SCHEMA_VERSION`], in the caller's transaction.
pub(super) fn migrate(c: &mut dyn SqlConnection) -> Work<()> {
    for statement in SCHEMA.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        c.execute(statement, &[])?;
    }
    if setting(c, SCHEMA_KEY)?.unwrap_or(1) >= SCHEMA_VERSION {
        return Ok(());
    }
    for (table, column, decl) in ADDED {
        if !has_column(c, table, column)? {
            c.execute(
                &format!("ALTER TABLE {table} ADD COLUMN {column} {decl}"),
                &[],
            )?;
        }
    }
    set(c, SCHEMA_KEY, SCHEMA_VERSION)
}

fn has_column(c: &mut dyn SqlConnection, table: &str, column: &str) -> Work<bool> {
    let found = c.query(
        "SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2",
        &[text(table), text(column)],
    )?;
    Ok(!found.is_empty())
}

fn setting(c: &mut dyn SqlConnection, name: &str) -> Work<Option<i64>> {
    let rows = c.query(
        "SELECT value FROM memory_settings WHERE name = ?1",
        &[text(name)],
    )?;
    Ok(match rows.first().and_then(|r| r.first()) {
        Some(SqlValue::Integer(n)) => Some(*n),
        _ => None,
    })
}

fn set(c: &mut dyn SqlConnection, name: &str, value: i64) -> Work<()> {
    c.execute(
        "INSERT INTO memory_settings (name, value) VALUES (?1, ?2) \
         ON CONFLICT (name) DO UPDATE SET value = excluded.value",
        &[text(name), int(value)],
    )?;
    Ok(())
}

/// Whether the person paused memory, as the database keeps it.
pub(super) fn paused(c: &mut dyn SqlConnection) -> Work<bool> {
    Ok(setting(c, PAUSED_KEY)?.is_some_and(|v| v != 0))
}

/// Keep the person's pause.
pub(super) fn set_paused(c: &mut dyn SqlConnection, paused: bool) -> Work<()> {
    set(c, PAUSED_KEY, i64::from(paused))
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reading the store's rows back: each column checked for the type the
//! store wrote, and a row of `COLUMNS` as a revision with its salt. A
//! row the store did not write is a backend failure.

use super::{public_id, Fail, SqlValue, Work};
use crate::*;

pub(crate) fn scope_of(name: &str) -> Option<MemoryScope> {
    match name {
        "user" => Some(MemoryScope::User),
        "app" => Some(MemoryScope::App),
        "agent" => Some(MemoryScope::Agent),
        _ => None,
    }
}

pub(crate) fn get_int(v: &SqlValue) -> Work<i64> {
    match v {
        SqlValue::Integer(n) => Ok(*n),
        _ => Err(Fail::Backend),
    }
}

pub(crate) fn get_u64(v: &SqlValue) -> Work<u64> {
    u64::try_from(get_int(v)?).map_err(|_| Fail::Backend)
}

pub(crate) fn get_text(v: &SqlValue) -> Work<String> {
    match v {
        SqlValue::Text(t) => Ok(t.clone()),
        _ => Err(Fail::Backend),
    }
}

pub(crate) fn get_opt_text(v: &SqlValue) -> Work<Option<String>> {
    match v {
        SqlValue::Null => Ok(None),
        other => get_text(other).map(Some),
    }
}

/// A row of [`COLUMNS`]: the revision as the store gives it, and its salt.
pub(crate) fn row(r: &[SqlValue]) -> Work<(Memory, Vec<u8>)> {
    if r.len() != 18 {
        return Err(Fail::Backend);
    }
    let scope = scope_of(&get_text(&r[1])?).ok_or(Fail::Backend)?;
    let place = Place {
        scope,
        owner: get_text(&r[2])?,
        container: get_opt_text(&r[3])?,
    };
    let salt = match &r[8] {
        SqlValue::Blob(b) => b.clone(),
        _ => return Err(Fail::Backend),
    };
    let source = match (get_opt_text(&r[13])?, &r[14]) {
        (Some(session), seq) => Some(Source {
            session: SessionId::new(session),
            seq: get_u64(seq)?,
        }),
        (None, _) => None,
    };
    let memory = Memory {
        reference: MemoryRef {
            id: public_id(get_int(&r[0])?),
            revision: u32::try_from(get_int(&r[6])?).map_err(|_| Fail::Backend)?,
            hash: get_text(&r[9])?,
        },
        place,
        text: get_text(&r[7])?,
        kind: MemoryKind::parse(&get_text(&r[10])?).ok_or(Fail::Backend)?,
        sensitive: get_int(&r[11])? != 0,
        origin: Origin::parse(&get_text(&r[12])?).ok_or(Fail::Backend)?,
        source,
        at: get_u64(&r[15])?,
        pinned: get_int(&r[4])? != 0,
        used: get_u64(&r[16])?,
        tainted: get_int(&r[17])? != 0,
        uses: get_u64(&r[5])?,
    };
    Ok((memory, salt))
}

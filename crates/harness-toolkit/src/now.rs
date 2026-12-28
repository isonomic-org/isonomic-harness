// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `now`: the current date and time in the person's time zone, or in a
//! named zone. The engine knows the zones and their offsets at a moment;
//! the tool only formats, and suggests close names for one it does not
//! know.

use crate::engine;
use harness_core::future::{ready, BoxFuture};
use harness_core::*;
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

/// The person's time zone for a session, as the engine knows it.
pub trait LocalZone: Send + Sync {
    /// The zone's name and its offset from UTC in minutes at `at`.
    fn zone(&self, session: &SessionId, at: Millis) -> (String, i32);

    /// A named zone's canonical name and its offset in minutes at `at`,
    /// found without ASCII case. None by default.
    fn offset_of(&self, _name: &str, _at: Millis) -> Option<(String, i32)> {
        None
    }

    /// The zone names, for suggestions. None by default.
    fn zones(&self) -> Vec<String> {
        Vec::new()
    }
}

/// The code of a zone name not known.
pub const UNKNOWN_ZONE: &str = "time.unknown_zone";

/// A fixed local zone plus a table of named zones, for tests.
#[derive(Clone, Debug)]
pub struct ZoneTable {
    /// The person's zone.
    pub local: FixedZone,
    /// Named zones and their offsets in minutes, in table order.
    pub zones: Vec<(String, i32)>,
}

impl LocalZone for ZoneTable {
    fn zone(&self, session: &SessionId, at: Millis) -> (String, i32) {
        self.local.zone(session, at)
    }

    fn offset_of(&self, name: &str, _at: Millis) -> Option<(String, i32)> {
        let found = self
            .zones
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name));
        found.cloned()
    }

    fn zones(&self) -> Vec<String> {
        self.zones.iter().map(|(n, _)| n.clone()).collect()
    }
}

/// Zone names close to `name`: those that hold it, without ASCII case,
/// then those whose last part is within two edits of it; at most three,
/// in table order.
pub fn close_zones(name: &str, zones: &[String]) -> Vec<String> {
    let want = name.to_ascii_lowercase();
    let holds = zones
        .iter()
        .filter(|z| z.to_ascii_lowercase().contains(&want));
    let near = zones.iter().filter(|z| {
        let last = z.rsplit('/').next().unwrap_or(z).to_ascii_lowercase();
        edits(&last, &want) <= 2
    });
    let mut out: Vec<String> = Vec::new();
    for z in holds.chain(near) {
        if out.len() < 3 && !out.contains(z) {
            out.push(z.clone());
        }
    }
    out
}

/// The edit distance between two texts, by characters.
fn edits(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(diag + usize::from(ca != *cb));
            diag = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// A fixed zone, for tests and fixtures.
#[derive(Clone, Debug)]
pub struct FixedZone {
    /// The zone's name, such as `America/New_York`.
    pub name: String,
    /// Its offset from UTC in minutes.
    pub offset_minutes: i32,
}

impl LocalZone for FixedZone {
    fn zone(&self, _session: &SessionId, _at: Millis) -> (String, i32) {
        (self.name.clone(), self.offset_minutes)
    }
}

/// `now`.
pub struct Now {
    zone: Arc<dyn LocalZone>,
}

impl Now {
    /// The tool, reading zones from `zone`.
    pub fn new(zone: Arc<dyn LocalZone>) -> Self {
        Self { zone }
    }

    /// The text for `at` in a zone: `Sunday, 15 November 2026, 09:30
    /// (America/New_York, UTC-05:00)`.
    pub fn format(at: Millis, name: &str, offset_minutes: i32) -> String {
        let local = at as i64 / 1000 + i64::from(offset_minutes) * 60;
        let days = local.div_euclid(86_400);
        let secs = local.rem_euclid(86_400);
        let (y, m, d) = harness_core::text::civil(days);
        const DAYS: [&str; 7] = [
            "Thursday",
            "Friday",
            "Saturday",
            "Sunday",
            "Monday",
            "Tuesday",
            "Wednesday",
        ];
        const MONTHS: [&str; 12] = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        let sign = if offset_minutes < 0 { '-' } else { '+' };
        let off = offset_minutes.unsigned_abs();
        format!(
            "{}, {d} {} {y}, {:02}:{:02} ({name}, UTC{sign}{:02}:{:02})",
            DAYS[days.rem_euclid(7) as usize],
            MONTHS[m as usize - 1],
            secs / 3600,
            secs % 3600 / 60,
            off / 60,
            off % 60
        )
    }
}

impl Tool for Now {
    fn spec(&self) -> ToolSpec {
        let zone = Value::object([
            ("type", Value::from("string")),
            ("description", Value::from("Zone name, like Asia/Tokyo")),
        ]);
        let input = Value::object([
            ("type", Value::from("object")),
            ("properties", Value::object([("zone", zone)])),
            ("required", Value::Array(Vec::new())),
        ]);
        let mut s = engine(
            "now",
            "The current date and time in the person's time zone, or in a named zone.",
            input,
        );
        s.concurrency = Concurrency::Parallel;
        s
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        let asked = input
            .get("zone")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let found = match asked {
            "" => Some(self.zone.zone(&cx.session, cx.now)),
            name => self.zone.offset_of(name, cx.now),
        };
        let done = match found {
            Some((name, offset)) => ToolDone::ok(Self::format(cx.now, &name, offset)),
            None => {
                let close = close_zones(asked, &self.zone.zones());
                let hint = match close.is_empty() {
                    true => "use a name like Europe/Paris".to_owned(),
                    false => format!("did you mean {}", close.join(", ")),
                };
                ToolDone::error(UNKNOWN_ZONE, &format!("unknown zone {asked}; {hint}"))
            }
        };
        ready(ToolOutput::Done(done))
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The three connection tools of the `connectors` kit: `connections`,
//! `connection_read` and `connection_act` (`docs/tools.md`). They have no
//! scope: a connection is the person's own, and policy judges the call by
//! its effects. The tools live in harness-toolkit.

use super::runtime::PlainSpec;
use super::{field, KitField};
use crate::kinds::{Concurrency, Effect};
use crate::offer::KitMember;

/// The kit the connection tools belong to.
pub const KIT: &str = "connectors";

const READ_IN: &[Effect] = &[Effect::ReadsPrivateData, Effect::IngestsUntrustedContent];
const ACT: &[Effect] = &[
    Effect::ReadsPrivateData,
    Effect::IngestsUntrustedContent,
    Effect::ActsOutward,
];
const CALL_FIELDS: &[KitField] = &[
    field(
        "connection",
        "string",
        "Handle from connections, like mail-1",
        true,
    ),
    field(
        "operation",
        "string",
        "Operation name from connections",
        true,
    ),
    field(
        "input",
        "string",
        "The operation's input, as JSON text",
        false,
    ),
];

/// `connections`, `connection_read`, `connection_act`, in that order.
pub const CONNECTION_SPECS: &[PlainSpec] = &[
    PlainSpec {
        name: "connections",
        description: "List the person's connected apps and their operations. Call it before the other connection tools.",
        fields: &[
            field("find", "string", "Only operations matching these words", false),
            field("part", "integer", "Part to show, from 1", false),
        ],
        effects: READ_IN,
        concurrency: Concurrency::Parallel,
        since_revision: 1,
    },
    PlainSpec {
        name: "connection_read",
        description: "Run a connected app's operation that only reads.",
        fields: CALL_FIELDS,
        effects: READ_IN,
        concurrency: Concurrency::Parallel,
        since_revision: 1,
    },
    PlainSpec {
        name: "connection_act",
        description: "Run a connected app's operation that changes or sends. The person is asked.",
        fields: CALL_FIELDS,
        effects: ACT,
        concurrency: Concurrency::Serial,
        since_revision: 1,
    },
];

/// A connection tool's spec by name.
pub fn connection_spec(name: &str) -> Option<&'static PlainSpec> {
    CONNECTION_SPECS.iter().find(|s| s.name == name)
}

/// A connection tool's place in the offer rule: `connections` is the
/// kit's core tool.
pub fn member(name: &str) -> Option<KitMember> {
    connection_spec(name).map(|s| KitMember {
        kit: KIT,
        core: s.name == "connections",
    })
}

/// The codes of a connection call.
pub mod connection_errors {
    /// Nothing is connected.
    pub const NONE: &str = "connection.none";
    /// The handle, the operation or the routing is refused.
    pub const DENIED: &str = "connection.denied";
    /// The connection needs the person to sign in again.
    pub const NEEDS_AUTH: &str = "connection.needs_auth";
    /// The connection cannot be reached.
    pub const OFFLINE: &str = "connection.offline";
    /// The service withdrew the operation.
    pub const GONE: &str = "connection.gone";
    /// The person declined a question the service asked.
    pub const DECLINED: &str = "connection.declined";
    /// Every code of this module.
    pub const ALL: &[&str] = &[NONE, DENIED, NEEDS_AUTH, OFFLINE, GONE, DECLINED];
}

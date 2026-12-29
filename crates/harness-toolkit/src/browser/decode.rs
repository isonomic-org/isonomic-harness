// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The element list a backend's page reader hands over, read from JSON
//! with hard limits, so hostile page content can neither panic the kit
//! nor make it hold more than a bounded amount.

use super::{MAX_NAME, MAX_VALUE};
use crate::web::parts::clip;
use crate::web::{WebError, WebResult};
use harness_core::kits::browser_errors as code;
use serde_json::Value as Json;

/// The most bytes of an element list.
pub const MAX_INPUT: usize = 1024 * 1024;
/// The most elements of a list.
pub const MAX_NODES: usize = 20_000;
/// The deepest nesting.
pub const MAX_DEPTH: usize = 64;
/// The longest role word.
const MAX_ROLE: usize = 24;
/// The longest option label kept.
const MAX_OPTION: usize = 40;

/// One element of a page, as a backend's page reader reports it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Node {
    /// Nesting level, from 0.
    pub depth: u8,
    /// `button`, `link`, `textbox`, `combobox`, `checkbox`, `radio`,
    /// `heading`, `text`, `frame`, or another role word of at most 24
    /// lower-case letters.
    pub role: String,
    /// Its name.
    pub name: String,
    /// A field's value; never set for a secret field.
    pub value: Option<String>,
    /// A list's option labels.
    pub options: Vec<String>,
    /// Of `checked`, `disabled`, `expanded`, `selected`, `required`,
    /// `active`.
    pub states: Vec<String>,
    /// A heading's level, 1 to 6.
    pub level: Option<u8>,
    /// The element's number when it can be acted on: `e` plus this.
    pub id: Option<u32>,
    /// A password, one-time code, card number or card code field.
    pub secret: bool,
    /// For a frame from another site: that site.
    pub site: Option<String>,
    /// For a frame that is not shown.
    pub hidden_frame: bool,
}

fn unreadable() -> WebError {
    WebError::new(code::FAILED, "The page could not be read.")
}

fn string(o: &serde_json::Map<String, Json>, key: &str, max: usize) -> WebResult<Option<String>> {
    match o.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(s)) => Ok(Some(clip(s, max))),
        Some(_) => Err(unreadable()),
    }
}

fn number(o: &serde_json::Map<String, Json>, key: &str, most: u64) -> WebResult<Option<u64>> {
    match o.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(n) => match n.as_u64() {
            Some(n) if n <= most => Ok(Some(n)),
            _ => Err(unreadable()),
        },
    }
}

fn flag(o: &serde_json::Map<String, Json>, key: &str) -> WebResult<bool> {
    match o.get(key) {
        None | Some(Json::Null) => Ok(false),
        Some(Json::Bool(b)) => Ok(*b),
        Some(_) => Err(unreadable()),
    }
}

fn strings(o: &serde_json::Map<String, Json>, key: &str, max: usize) -> WebResult<Vec<String>> {
    match o.get(key) {
        None | Some(Json::Null) => Ok(Vec::new()),
        Some(Json::Array(items)) => items
            .iter()
            .map(|i| match i {
                Json::String(s) => Ok(clip(s, max)),
                _ => Err(unreadable()),
            })
            .collect(),
        Some(_) => Err(unreadable()),
    }
}

fn node(item: &Json) -> WebResult<Node> {
    let Json::Object(o) = item else {
        return Err(unreadable());
    };
    let role = string(o, "role", MAX_ROLE + 8)?.unwrap_or_default();
    let words = !role.is_empty() && role.len() <= MAX_ROLE;
    if !words || !role.bytes().all(|b| b.is_ascii_lowercase()) {
        return Err(unreadable());
    }
    let secret = flag(o, "secret")?;
    let value = string(o, "value", MAX_VALUE)?.filter(|_| !secret);
    Ok(Node {
        depth: number(o, "depth", MAX_DEPTH as u64)?.unwrap_or(0) as u8,
        role,
        name: string(o, "name", MAX_NAME)?.unwrap_or_default(),
        value,
        options: strings(o, "options", MAX_OPTION)?,
        states: strings(o, "states", 16)?,
        level: number(o, "level", 6)?.map(|n| n.max(1) as u8),
        id: number(o, "id", u64::from(u32::MAX))?.map(|n| n as u32),
        secret,
        site: string(o, "site", 253)?,
        hidden_frame: flag(o, "hidden_frame")?,
    })
}

/// Decode a JSON array of nodes (keys as the field names of [`Node`];
/// unknown keys ignored; missing keys default). Never panics. More than
/// [`MAX_INPUT`] bytes, [`MAX_NODES`] nodes or a depth over [`MAX_DEPTH`],
/// or input that is not such an array, is `browser.failed` with
/// `The page could not be read.` Strings are clipped as they are read.
pub fn decode(input: &[u8]) -> WebResult<Vec<Node>> {
    if input.len() > MAX_INPUT {
        return Err(unreadable());
    }
    let Ok(Json::Array(items)) = serde_json::from_slice::<Json>(input) else {
        return Err(unreadable());
    };
    if items.len() > MAX_NODES {
        return Err(unreadable());
    }
    items.iter().map(node).collect()
}

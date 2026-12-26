// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A question a service asks the person while one of its calls runs, and
//! the checks on the form and on each answer (`docs/tools.md`).

use harness_core::future::BoxFuture;
use harness_core::{Number, Value};

/// The most fields one form may have.
pub const FIELDS_MAX: usize = 4;
/// The most options one choice may have.
pub const OPTIONS_MAX: usize = 8;
/// The most bytes of a service's message the person is shown.
pub const MESSAGE_MAX: usize = 500;

/// The kind of one form field.
#[derive(Clone, Debug, PartialEq)]
pub enum AskKind {
    /// Free text.
    Text,
    /// A number.
    Number,
    /// Yes or no.
    Boolean,
    /// One of at most 8 options.
    Choice(Vec<String>),
    /// A nested object or list: never asked.
    Nested,
}

/// One field of a form.
#[derive(Clone, Debug, PartialEq)]
pub struct AskField {
    /// The name the service reads the answer by.
    pub name: String,
    /// What the person is shown.
    pub label: String,
    /// What it takes.
    pub kind: AskKind,
    /// Whether an answer is needed.
    pub required: bool,
}

/// A question a service asks the person during a call.
#[derive(Clone, Debug, PartialEq)]
pub struct AskForm {
    /// Who asks, for the person: the connection's label.
    pub source: String,
    /// The engine vouches for the source.
    pub verified: bool,
    /// The service's message; shown cut to 500 bytes.
    pub message: String,
    /// At most 4 fields. Empty with `open`.
    pub fields: Vec<AskField>,
    /// An address the person may open. Shown as text, never opened.
    pub open: Option<String>,
}

/// What the person answered.
#[derive(Clone, Debug, PartialEq)]
pub enum AskReply {
    /// The values, by field name.
    Accept(Vec<(String, Value)>),
    /// The person said no, or skipped.
    Decline,
    /// The question was dropped: the turn stopped, or answers kept failing.
    Cancel,
}

/// Asks the person. The host implements it over the question path.
pub trait Asker: Send + Sync + std::fmt::Debug {
    /// Ask, and wait for the reply.
    fn ask(&self, form: AskForm) -> BoxFuture<'_, AskReply>;
}

/// `Err(reason)` for a form that is declined without asking: more than 4
/// fields, a nested field, a choice of more than 8 options, or no field
/// and no address.
pub fn admit_form(form: &AskForm) -> Result<(), &'static str> {
    if form.fields.len() > FIELDS_MAX {
        return Err("more than 4 fields");
    }
    for f in &form.fields {
        match &f.kind {
            AskKind::Nested => return Err("a nested field"),
            AskKind::Choice(options) if options.len() > OPTIONS_MAX => {
                return Err("a choice of more than 8 options")
            }
            _ => {}
        }
    }
    if form.fields.is_empty() && form.open.is_none() {
        return Err("nothing to answer");
    }
    Ok(())
}

/// The typed value of an answer text, or `None` when it does not fit.
pub fn check_answer(field: &AskField, text: &str) -> Option<Value> {
    let t = text.trim();
    match &field.kind {
        AskKind::Text if t.is_empty() && field.required => None,
        AskKind::Text => Some(Value::from(t)),
        AskKind::Number => {
            if let Ok(u) = t.parse::<u64>() {
                return Some(Value::Number(Number::Unsigned(u)));
            }
            if let Ok(i) = t.parse::<i64>() {
                return Some(Value::Number(Number::Signed(i)));
            }
            t.parse::<f64>()
                .ok()
                .filter(|f| f.is_finite())
                .map(|f| Value::Number(Number::Float(f)))
        }
        AskKind::Boolean => match t.to_ascii_lowercase().as_str() {
            "yes" | "true" => Some(Value::Bool(true)),
            "no" | "false" => Some(Value::Bool(false)),
            _ => None,
        },
        AskKind::Choice(options) => options
            .iter()
            .find(|o| o.eq_ignore_ascii_case(t))
            .map(|o| Value::from(o.as_str())),
        AskKind::Nested => None,
    }
}

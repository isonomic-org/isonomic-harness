// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Isonomic Harness standard tools, one wave at a time.
//!
//! Milestone 0 ships four engine tools: [`AskUser`], [`Todo`], [`PlanTool`]
//! and [`Now`] (time and context). The service traits for later waves are
//! defined now, each with a fake, in [`services`]: artifacts (wave 3) and
//! connections; memory is its own crate, harness-memory. The web kit
//! ([`web`]) reads pages through [`web::Egress`] and searches through a
//! [`web::SearchProvider`]; the browser kit ([`browser`]) works a page
//! through [`browser::Surface`]. The connectors kit ([`connectors`],
//! [`ConnectorsKit`]) ships `connections`, `connection_read` and
//! `connection_act` over [`services::Connections`].
//!
//! Two kits ship over their own service traits: [`files`] over
//! [`files::FileSystem`] and [`shell`] over [`shell::ExecBackend`].
//!
//! Each kit registers with the host as a [`harness_tools::Kit`]:
//! [`FilesKit`], [`ShellKit`], [`WebKit`], [`BrowserKit`] and
//! [`ConnectorsKit`].
//!
//! Tools never panic: bad input is a readable error result.

pub mod agents;
pub mod browser;
mod connected;
pub mod connectors;
pub mod documents;
pub mod faults;
pub mod files;
pub mod grants;
mod kits;
pub mod media;
mod now;
mod placed;
pub mod services;
pub mod sessions;
pub mod shell;
mod state;
mod suite;
pub mod web;

pub use agents::AgentsKit;
pub use browser::BrowserKit;
#[allow(deprecated)]
pub use connected::connected;
pub use connectors::{ConnTool, ConnectorsKit};
pub use documents::DocumentsKit;
pub use files::FilesKit;
pub use grants::{Grants, MemoryGrants, Standing};
pub use media::MediaKit;
pub use now::{FixedZone, LocalZone, Now};
pub use shell::ShellKit;
pub use state::{PlanTool, Todo};
pub use web::WebKit;

use harness_core::ask::user::{
    ask_user_spec, ASK_OPTIONS_MAX, ASK_OPTIONS_MIN, ASK_OPTION_MAX, ASK_PROMPT_MAX,
};
use harness_core::future::{ready, BoxFuture};
use harness_core::*;
use harness_tools::{QuestionSpec, Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

pub(crate) fn schema(props: &[(&str, &str)], required: &[&str]) -> Value {
    Value::object([
        ("type", Value::from("object")),
        (
            "properties",
            Value::object(
                props
                    .iter()
                    .map(|(k, t)| (*k, Value::object([("type", Value::from(*t))]))),
            ),
        ),
        ("required", Value::from(required.to_vec())),
    ])
}

pub(crate) fn engine(name: &str, description: &str, input_schema: Value) -> ToolSpec {
    ToolSpec {
        name: name.into(),
        description: description.into(),
        input_schema,
        kind: ToolKind::Engine,
        effects: Vec::new(),
        concurrency: Concurrency::Serial,
        scope: None,
    }
}

/// `ask_user`: ask the person a question; the answer is the result.
#[derive(Debug, Default)]
pub struct AskUser;

impl AskUser {
    fn question(input: &Value) -> Result<QuestionSpec, String> {
        let prompt = input.get("prompt").and_then(Value::as_str).map(str::trim);
        let prompt = prompt
            .filter(|p| !p.is_empty())
            .ok_or("ask_user needs a `prompt`.")?;
        if prompt.chars().count() > ASK_PROMPT_MAX {
            return Err(format!("prompt is at most {ASK_PROMPT_MAX} characters."));
        }
        let options = match input.get("options") {
            Some(Value::Array(items)) => Self::options(items)?,
            _ => Vec::new(),
        };
        let flag = |k: &str| matches!(input.get(k), Some(Value::Bool(true)));
        let free_text =
            options.is_empty() || !matches!(input.get("free_text"), Some(Value::Bool(false)));
        Ok(QuestionSpec {
            prompt: prompt.to_owned(),
            options,
            multiple: flag("multiple"),
            free_text,
        })
    }

    /// The choices, with ids `1` to `n`. An option recorded as an object
    /// `{id, label}` before the limits is read by its label.
    fn options(items: &[Value]) -> Result<Vec<Choice>, String> {
        if items.is_empty() {
            return Ok(Vec::new());
        }
        if !(ASK_OPTIONS_MIN..=ASK_OPTIONS_MAX).contains(&items.len()) {
            return Err(format!(
                "Give {ASK_OPTIONS_MIN} to {ASK_OPTIONS_MAX} options, or none."
            ));
        }
        let mut options = Vec::new();
        for (i, item) in items.iter().enumerate() {
            let label = match item {
                Value::Object(_) => item.get("label").and_then(Value::as_str),
                _ => item.as_str(),
            };
            let label = label.map(str::trim).unwrap_or_default();
            if label.is_empty() || label.chars().count() > ASK_OPTION_MAX {
                return Err(format!("An option is 1 to {ASK_OPTION_MAX} characters."));
            }
            options.push(Choice {
                id: format!("{}", i + 1),
                label: label.to_owned(),
            });
        }
        Ok(options)
    }
}

impl Tool for AskUser {
    fn spec(&self) -> ToolSpec {
        ask_user_spec()
    }

    fn call<'a>(&'a self, input: &'a Value, _cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        ready(match Self::question(input) {
            Ok(q) => ToolOutput::Ask(q),
            Err(msg) => ToolOutput::Done(ToolDone::error("tool.input", &msg)),
        })
    }
}

/// The Milestone 0 toolkit, ready to register.
pub fn toolkit(zone: Arc<dyn LocalZone>) -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(AskUser),
        Arc::new(Todo::default()),
        Arc::new(PlanTool::default()),
        Arc::new(Now::new(zone)),
    ]
}

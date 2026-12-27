// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tools one session may call.

use crate::Tool;
use harness_core::offer::bytes::{spec_bytes, CLIENT_SPEC_MAX};
use harness_core::*;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Who runs a tool.
#[derive(Clone)]
pub enum Handler {
    /// The host runs it.
    Engine(Arc<dyn Tool>),
    /// The app that registered it runs it.
    Client {
        /// That app.
        app: AppId,
    },
    /// A Cell runs it (refused until Milestone 6).
    Cell,
}

impl core::fmt::Debug for Handler {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Handler::Engine(_) => f.write_str("Engine"),
            Handler::Client { app } => write!(f, "Client({app})"),
            Handler::Cell => f.write_str("Cell"),
        }
    }
}

/// Where a tool of a session stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    /// In the tool list the model is sent.
    #[default]
    Offered,
    /// Left out by the count or the bytes; found and run through
    /// `find_tool`.
    Findable,
}

/// A registered tool.
#[derive(Clone, Debug)]
pub struct Entry {
    /// How it is offered to the model.
    pub spec: ToolSpec,
    /// Who runs it.
    pub handler: Handler,
    /// Calls to it create a delegated child session.
    pub delegates: bool,
    /// Offered, or reached only through `find_tool`.
    pub place: Place,
}

/// Why a registration was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryError {
    /// A client registration contained a spec of another kind.
    NotClient(String),
    /// The name is taken by a tool the caller does not own, is reserved
    /// for the engine, or is not a usable client tool name.
    Taken(String),
    /// A client spec over the per-tool limit: its name and bytes.
    SpecTooLarge(String, usize),
}

/// True for a name no client may register: every kit spec name, the
/// runtime and connection tools, `now`, `todo`, `plan`, the skill tools
/// and the display tools. The ask widgets are the apps' own to register.
pub fn reserved(name: &str) -> bool {
    use harness_core::{display, kits, skills};
    !ask_widget(name)
        && (kits::kit_spec(name).is_some()
            || kits::RESERVED.contains(&name)
            || skills::SKILL_SPECS.iter().any(|s| s.name == name)
            || display::DISPLAY_SPECS.iter().any(|d| d.name == name))
}

/// An ask widget: the app registers it, its nested schema is bounded by
/// the preset's ask list and not by the client spec limit.
fn ask_widget(name: &str) -> bool {
    harness_core::ask::ASK_SPECS.iter().any(|a| a.name == name)
}

/// True for a usable client tool name: `[a-z][a-z0-9_]{0,63}`, with no
/// two underscores in a row.
pub fn client_name_ok(name: &str) -> bool {
    let mut chars = name.chars();
    let first = chars.next().is_some_and(|c| c.is_ascii_lowercase());
    let rest = name
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    first && rest && name.len() <= 64 && !name.contains("__")
}

/// The tools of one session, by name. Scoped per session: building one is
/// the host's job, from the preset's allow-list and the owner app's client
/// tools.
#[derive(Clone, Debug, Default)]
pub struct Registry {
    entries: BTreeMap<String, Entry>,
}

impl Registry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add an engine tool.
    pub fn add_engine(&mut self, tool: Arc<dyn Tool>) {
        let spec = tool.spec();
        self.entries.insert(
            spec.name.clone(),
            Entry {
                spec,
                handler: Handler::Engine(tool),
                delegates: false,
                place: Place::Offered,
            },
        );
    }

    /// Add an engine tool whose calls create a delegated child session.
    pub fn add_delegating(&mut self, tool: Arc<dyn Tool>) {
        self.add_engine(tool.clone());
        if let Some(e) = self.entries.get_mut(&tool.spec().name) {
            e.delegates = true;
        }
    }

    /// Register `app`'s client tools, replacing its earlier set whole, or
    /// changing nothing. Every spec must be of kind `client`, at most
    /// 800 bytes (an ask widget is exempt), with a usable name that no other tool holds and the
    /// engine does not reserve.
    pub fn register_client(
        &mut self,
        app: &AppId,
        specs: Vec<ToolSpec>,
    ) -> Result<(), RegistryError> {
        for s in &specs {
            if s.kind != ToolKind::Client {
                return Err(RegistryError::NotClient(s.name.clone()));
            }
            if !client_name_ok(&s.name) || reserved(&s.name) {
                return Err(RegistryError::Taken(s.name.clone()));
            }
            let bytes = spec_bytes(s);
            if bytes > CLIENT_SPEC_MAX && !ask_widget(&s.name) {
                return Err(RegistryError::SpecTooLarge(s.name.clone(), bytes));
            }
            if let Some(e) = self.entries.get(&s.name) {
                if !matches!(&e.handler, Handler::Client { app: a } if a == app) {
                    return Err(RegistryError::Taken(s.name.clone()));
                }
            }
        }
        self.entries
            .retain(|_, e| !matches!(&e.handler, Handler::Client { app: a } if a == app));
        for spec in specs {
            self.entries.insert(
                spec.name.clone(),
                Entry {
                    spec,
                    handler: Handler::Client { app: app.clone() },
                    delegates: false,
                    place: Place::Offered,
                },
            );
        }
        Ok(())
    }

    /// Add a Cell tool's spec (calls are refused until Milestone 6).
    pub fn add_cell(&mut self, spec: ToolSpec) {
        self.entries.insert(
            spec.name.clone(),
            Entry {
                spec,
                handler: Handler::Cell,
                delegates: false,
                place: Place::Offered,
            },
        );
    }

    /// A tool by name.
    pub fn get(&self, name: &str) -> Option<&Entry> {
        self.entries.get(name)
    }

    /// Keep only the named tools (the preset's allow-list); client tools are
    /// always kept.
    pub fn retain_named(&mut self, names: &[String]) {
        self.entries.retain(|n, e| {
            matches!(e.handler, Handler::Client { .. }) || names.iter().any(|x| x == n)
        });
    }

    /// Drop every kit tool, so a new offer can add its own.
    pub fn drop_kit_tools(&mut self) {
        self.entries
            .retain(|_, e| !matches!(&e.handler, Handler::Engine(t) if t.kit().is_some()));
    }

    /// The specs offered to the model, by name: findable tools are left
    /// out.
    pub fn specs(&self) -> Vec<ToolSpec> {
        let offered = self.entries.values().filter(|e| e.place == Place::Offered);
        offered.map(|e| e.spec.clone()).collect()
    }

    /// Specs of every tool, offered or findable, by name.
    pub fn all_specs(&self) -> Vec<ToolSpec> {
        self.entries.values().map(|e| e.spec.clone()).collect()
    }

    /// Marks the named tools findable and every other one offered.
    pub fn place(&mut self, findable: &[String]) {
        for (name, e) in &mut self.entries {
            e.place = match findable.contains(name) {
                true => Place::Findable,
                false => Place::Offered,
            };
        }
    }

    /// Specs of findable tools, in the order of `names`.
    pub fn findable(&self, names: &[String]) -> Vec<ToolSpec> {
        names
            .iter()
            .filter_map(|n| self.entries.get(n))
            .filter(|e| e.place == Place::Findable)
            .map(|e| e.spec.clone())
            .collect()
    }

    /// Whether the registry is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Isonomic Skills in the harness (`docs/skills.md`).
//!
//! A skill is a folder that teaches an agent one kind of task, in the open
//! skill format (R16): a `SKILL.md` with a short header and instructions,
//! and optional files beside it. **A skill is data and never authority**:
//! nothing a skill carries changes a verdict, a grant, a budget or an
//! offered tool.
//!
//! - [`header`]: the header reader and every rule of the format.
//! - [`catalog`]: which enabled skills a session is offered, in what
//!   order, and the catalog that fits the profile's budget.
//! - [`SkillStore`]: where skills come from, with [`MemorySkills`] as the
//!   fake and [`store::contract`] as the suite every store runs.
//! - [`SkillKit`]: the tools `skill_view` and `skill_search`, and
//!   `skill_save` ([`save`]), which proposes a personal skill that stays
//!   off until the person approves it.
//! - [`SkillsKit`]: those tools as a kit to register with the host.
//!
//! The crate has no I/O: no files, processes or network.

pub mod catalog;
pub mod header;
mod kit;
pub mod loaded;
mod memory;
mod reader;
pub mod save;
mod search;
pub mod store;
mod tools;

pub use kit::SkillsKit;
pub use memory::MemorySkills;
pub use reader::Node;
pub use store::{Root, SkillAt, SkillStore, StoreError, StoredSkill};
pub use tools::{errors, parts, Offered, SkillKit};

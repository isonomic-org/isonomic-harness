// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`SkillsKit`]: the skill tools as a [`Kit`], to register with the host.

use crate::{SkillKit, SkillStore};
use harness_core::future::{ready, BoxFuture};
use harness_core::*;
use harness_tools::{Kit, Tool};
use std::any::Any;
use std::sync::Arc;

/// The skill tools over a skill store, and what each session may load.
/// The host builds each session's catalog through [`skills`](Self::skills).
pub struct SkillsKit {
    kit: Arc<SkillKit>,
    tools: Vec<Arc<dyn Tool>>,
}

impl SkillsKit {
    /// The kit over `store`.
    pub fn new(store: Arc<dyn SkillStore>) -> Arc<Self> {
        let kit = SkillKit::new(store);
        let tools = kit.tools();
        Arc::new(Self { kit, tools })
    }

    /// The skill tools and what each session may load.
    pub fn skills(&self) -> &Arc<SkillKit> {
        &self.kit
    }
}

impl Kit for SkillsKit {
    fn name(&self) -> &'static str {
        "skills"
    }

    fn tools(&self, _: &AppId, _: &SessionId, _: &SessionClass) -> Vec<Arc<dyn Tool>> {
        self.tools.clone()
    }

    /// A fork is offered what its parent is.
    fn open(&self, session: &SessionId, from: Option<&SessionId>, log: &[SessionEvent]) {
        if let Some(from) = from {
            self.kit.fork(from, session);
        }
        self.kit.loaded(session, log);
    }

    /// Mark a first page as loaded when the loop claims its message.
    fn heard(&self, session: &SessionId, content: &[Block]) {
        for loaded in content.iter().filter_map(crate::loaded::Loaded::from_block) {
            self.kit
                .shown()
                .entry(session.clone())
                .or_default()
                .insert(loaded);
        }
    }

    /// What was loaded before the compaction is shown whole again.
    fn compacted(&self, session: &SessionId) {
        self.kit.compacted(session);
    }

    /// Nothing is stored for a session: what it may load goes with
    /// [`drop_sessions`](Kit::drop_sessions).
    fn forget<'a>(&'a self, _: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>> {
        ready(Ok(()))
    }

    fn drop_sessions(&self, sessions: &[SessionId]) {
        self.kit.forget(sessions);
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }
}

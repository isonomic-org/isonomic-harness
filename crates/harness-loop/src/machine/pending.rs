// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The offered tools, which change only between turns: a list taken while
//! a turn is open waits for the turn's end, so every step of a turn sends
//! the same tools and system text.

use super::Session;
use crate::*;

impl Session {
    /// A new tool list: applied now when no turn is open, else held.
    pub(crate) fn take_tools(&mut self, specs: Vec<ToolSpec>) {
        if self.turn.is_some() {
            self.pending_tools = Some(specs);
        } else {
            self.set_tools(specs);
        }
    }

    /// Applies a held tool list once no turn is open.
    pub(crate) fn apply_pending_tools(&mut self) {
        if self.turn.is_none() {
            if let Some(specs) = self.pending_tools.take() {
                self.set_tools(specs);
            }
        }
    }

    /// The offered tools changed. When that changes the preset's system
    /// prompt (its tools section comes or goes), record the new one; later
    /// requests use the latest `system(preset)`.
    fn set_tools(&mut self, specs: Vec<ToolSpec>) {
        self.cfg.set_tools(specs);
        let current = self.events.iter().rev().find_map(|e| match &e.event {
            Event::System(s) if s.origin == SystemOrigin::Preset => Some(&s.text),
            _ => None,
        });
        let text = self.preset_prompt();
        if current.is_some_and(|c| c != &text) {
            self.emit_preset_prompt(text);
        }
    }
}

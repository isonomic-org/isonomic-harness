// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The offered tools, which change only between turns: a list taken while
//! a turn is open waits for the turn's end, so every step of a turn sends
//! the same tools and system text.

use super::Session;
use crate::*;

/// The findable tools and the line naming them, from a new offer.
pub(crate) type Found = (Vec<ToolSpec>, Option<String>);

impl Session {
    /// A new tool list, with the findable tools of a new offer: applied now
    /// when no turn is open, else held.
    pub(crate) fn take_tools(&mut self, specs: Vec<ToolSpec>, found: Option<Found>) {
        if self.turn.is_some() {
            let found = match (found, self.pending_tools.take()) {
                (None, Some((_, held))) => held,
                (found, _) => found,
            };
            self.pending_tools = Some((specs, found));
        } else {
            self.set_tools(specs, found);
        }
    }

    /// Applies a held tool list once no turn is open.
    pub(crate) fn apply_pending_tools(&mut self) {
        if self.turn.is_none() {
            if let Some((specs, found)) = self.pending_tools.take() {
                self.set_tools(specs, found);
            }
        }
    }

    /// The offered tools changed. When that changes the preset's system
    /// prompt (its tools section comes or goes), record the new one; later
    /// requests use the latest `system(preset)`.
    fn set_tools(&mut self, specs: Vec<ToolSpec>, found: Option<Found>) {
        if let Some((findable, line)) = found {
            self.cfg.findable = findable;
            self.cfg.left_out_line = line;
        }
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

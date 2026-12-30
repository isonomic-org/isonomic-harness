// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The preset's system text as the session writes it.

use crate::*;

impl Session {
    /// The preset's system prompt for the tools offered now, then the
    /// app's component catalog while a display or ask tool is offered,
    /// then the shell line while `run_command` is, then the skill catalog
    /// when the session has one.
    pub(crate) fn preset_prompt(&self) -> String {
        let cfg = &self.cfg;
        let tools = !cfg.tools.is_empty();
        let mut text = cfg
            .preset
            .system_prompt_with(tools, cfg.left_out_line.as_deref());
        let ingests = |t: &ToolSpec| t.effects.contains(&Effect::IngestsUntrustedContent);
        let note = (cfg.outside_frame && cfg.tools.iter().any(ingests))
            .then_some(harness_core::frame::FRAME_NOTE);
        for section in [
            cfg.catalog(),
            cfg.shell.as_deref(),
            cfg.skills.as_deref(),
            note,
        ]
        .into_iter()
        .flatten()
        {
            text.push_str(if text.is_empty() { "" } else { "\n\n" });
            text.push_str(section);
        }
        text
    }

    pub(crate) fn emit_preset_prompt(&mut self, text: String) {
        self.emit(
            None,
            Event::System(System {
                untrusted: false,
                memory_layout: None,
                origin: SystemOrigin::Preset,
                memory: Vec::new(),
                memory_policy: None,
                text,
                context: None,
            }),
        );
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Shorthands for fixture scripts.

use crate::recorder::{Ctx, Recorder};
use harness_core::*;

/// An interactive session for `app` on `preset`.
pub fn interactive(r: &mut Recorder, app: &str, preset: &str, profile: Profile) -> Ctx {
    r.session(interactive_start(app, preset, profile), "local:small")
}

/// The `session.start` of [`interactive`].
pub fn interactive_start(app: &str, preset: &str, profile: Profile) -> SessionStart {
    SessionStart {
        depth: 0,
        flags: None,
        memory_off: false,
        outside_frame: false,
        policy: None,
        class: SessionClass::Interactive,
        app: AppId::from(app),
        principal: Principal {
            kind: PrincipalKind::User,
            id: None,
        },
        preset: PresetRef {
            id: PresetId::from(preset),
            version: 1,
        },
        parent: None,
        profile: Some(profile),
        model: None,
        limits: None,
        components: None,
    }
}

/// A tool call.
pub fn call(id: &str, tool: &ToolSpec, input: Value, batch: Option<u32>) -> ToolCall {
    ToolCall {
        call: CallId::from(id),
        tool: tool.name.clone(),
        kind: tool.kind.clone(),
        input,
        input_raw: None,
        effects: tool.effects.clone(),
        batch,
        child: None,
    }
}

/// A tool result.
pub fn result(call: &str, outcome: ToolOutcome, content: Vec<Block>) -> ToolResult {
    ToolResult {
        meta: None,
        call: CallId::from(call),
        outcome,
        content,
        error: None,
        truncated: None,
        duration_ms: None,
        display: None,
    }
}

/// One text block.
pub fn text(s: &str) -> Vec<Block> {
    vec![Block::text(s)]
}

/// A decider.
pub fn by(scope: DeciderScope, app: Option<&str>) -> Decider {
    Decider {
        scope,
        app: app.map(AppId::from),
    }
}

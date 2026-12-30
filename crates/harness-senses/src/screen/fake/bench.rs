// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The scripted desktop as the suite's bench: the start scene of
//! [`crate::screen::contract`], kept faults and backend, and its counters.

use super::script::{Effect, Scene, Win};
use super::ScriptedDesktop;
use crate::screen::contract::{Bench, KEYS, NOTES};
use crate::screen::{AppRef, Clip, Desktop, ScreenAction};
use harness_core::SessionId;

const SHOPPING: &[&str] = &[
    "button \"New\"",
    "textbox \"Title\" = \"Milk\"",
    "textbox \"Password\" = \"hunter2\" (focused) (secure)",
    "text \"2 items\"",
    "dialog \"Tip\"",
    "  button \"Close\"",
];

fn start() -> Scene {
    let app = |id: &str, name: &str| AppRef {
        id: id.into(),
        name: name.into(),
    };
    let desk = ScriptedDesktop::new()
        .window(Win::new(app(NOTES, "Notes"), "Shopping", SHOPPING))
        .window(Win::new(
            app(KEYS, "Keys"),
            "Bank login",
            &["textbox \"User\""],
        ))
        .excluded(KEYS)
        .protected("org.example.prompt")
        .effect(NOTES, "escape", ScreenAction::Key, Effect::Closes)
        .clipboard(Clip::Text("old".into()))
        .interrupt_at(1);
    desk.scene.into_inner().unwrap_or_else(|e| e.into_inner())
}

impl Bench for ScriptedDesktop {
    fn desktop(&self) -> &dyn Desktop {
        self
    }

    fn reset(&self) -> SessionId {
        let mut s = self.lock();
        let mut fresh = start();
        fresh.faults = std::mem::take(&mut s.faults);
        fresh.cell = s.cell;
        fresh.resets = s.resets + 1;
        *s = fresh;
        SessionId::new(format!("ses_contract_{}", s.resets))
    }

    fn change_window(&self) {
        let lines = SHOPPING[1..].iter().map(|l| (*l).to_owned()).collect();
        self.change(NOTES, lines);
    }

    fn conceal_clipboard(&self, text: &str) {
        let mut s = self.lock();
        s.clipboard = Some(Clip::Text(text.into()));
        s.concealed = true;
    }

    fn sent(&self) -> usize {
        self.lock().sent.len()
    }

    fn calls(&self) -> usize {
        ScriptedDesktop::calls(self, "*")
    }
}

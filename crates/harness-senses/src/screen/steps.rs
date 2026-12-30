// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The input of an action: the action word, a step line of a batch, and
//! the check every action passes before anything is resolved, which also
//! writes its text in canonical form.

use super::geometry::parse_point;
use super::keys::{
    blocked, modifier_words, parse_chord, parse_modifiers, parse_resize, parse_scroll,
};
use super::lines::is_ref;
use super::ScreenAction::{self, *};
use crate::{SenseError, SenseResult};
use harness_core::kits::computer_errors::{BAD_INPUT, BLOCKED_KEY, TOO_LONG, TOO_MANY};

/// The most steps of a batch.
pub const STEPS_MAX: usize = 8;
/// The longest text typed or set at a time, in characters.
pub(crate) const TEXT_MAX: usize = 2_000;

/// One step of a batch, or the input of one `screen_act`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// What to do.
    pub action: ScreenAction,
    /// `e7`, `o4` or `640,400`, as written.
    pub target: Option<String>,
    /// Text, chord, option, direction, menu path, app or size, as written.
    pub text: String,
    /// The end of a drag, as written.
    pub to: Option<String>,
}

const WORDS: [(&str, ScreenAction); 15] = [
    ("click", Click),
    ("double_click", DoubleClick),
    ("right_click", RightClick),
    ("middle_click", MiddleClick),
    ("type", Type),
    ("set", Set),
    ("key", Key),
    ("select", Select),
    ("scroll", Scroll),
    ("drag", Drag),
    ("menu", Menu),
    ("open", Open),
    ("focus", Focus),
    ("quit", Quit),
    ("resize", Resize),
];

/// The word of an action.
pub(crate) fn word(action: ScreenAction) -> &'static str {
    WORDS
        .iter()
        .find(|(_, a)| *a == action)
        .map_or("action", |(w, _)| w)
}

fn bad(message: impl Into<String>) -> SenseError {
    SenseError::new(BAD_INPUT, message)
}

/// The action a word names. `computer.bad_input` listing the words.
pub fn parse_action(word: &str) -> SenseResult<ScreenAction> {
    let w = word.trim().to_ascii_lowercase();
    if let Some((_, a)) = WORDS.iter().find(|(n, _)| *n == w) {
        return Ok(*a);
    }
    if ["hover", "hold", "release"].contains(&w.as_str()) {
        return Err(bad("hover, hold and release are not available."));
    }
    let all: Vec<&str> = WORDS.iter().map(|(n, _)| *n).collect();
    Err(bad(format!("action is one of: {}.", all.join(", "))))
}

/// Whether a word of a step line is a target: a ref or a point.
fn is_spot(word: &str) -> bool {
    is_ref(word) || parse_point(word).is_some()
}

/// The actions that act on an app by name.
pub(crate) fn on_app(action: ScreenAction) -> bool {
    matches!(action, Open | Focus | Quit | Resize)
}

/// The four clicks.
pub(crate) fn is_click(action: ScreenAction) -> bool {
    matches!(action, Click | DoubleClick | RightClick | MiddleClick)
}

/// One step line: the action word, then white space, then the rest. For
/// the clicks, `type`, `set`, `key`, `select`, `scroll` and `drag`, a first
/// word that is a ref or a point is the target; for `drag` the next word is
/// the end. The rest, trimmed, is the text. For `menu` the whole rest is
/// the text. `open`, `focus`, `quit` and `resize` are not batched.
pub fn parse_step(line: &str) -> SenseResult<Step> {
    let line = line.trim();
    let (head, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let action = parse_action(head)?;
    if on_app(action) {
        return Err(bad(format!("{} cannot be in a batch.", word(action))));
    }
    let mut rest = rest.trim();
    let mut step = Step {
        action,
        target: None,
        text: String::new(),
        to: None,
    };
    let take = |rest: &mut &str| -> Option<String> {
        let (first, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let hit = is_spot(first).then(|| first.to_owned());
        if hit.is_some() {
            *rest = after.trim();
        }
        hit
    };
    if action != Menu {
        step.target = take(&mut rest);
        if action == Drag {
            step.to = take(&mut rest);
        }
    }
    step.text = rest.to_owned();
    Ok(step)
}

/// A `steps` input: 1 to 8 non-empty lines. `computer.too_many` over 8;
/// a failing line's message starts "Step N: ".
pub fn parse_steps(text: &str) -> SenseResult<Vec<Step>> {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return Err(bad("steps is empty."));
    }
    if lines.len() > STEPS_MAX {
        return Err(SenseError::new(TOO_MANY, "At most 8 steps."));
    }
    let numbered = lines.iter().enumerate();
    numbered
        .map(|(i, l)| parse_step(l).map_err(|e| step_error(i + 1, e)))
        .collect()
}

/// An error of step `n`, its message prefixed.
pub(crate) fn step_error(n: usize, e: SenseError) -> SenseError {
    SenseError::new(e.code, format!("Step {n}: {}", e.message))
}

/// Check an action's input as `screen_act` takes it, and write its text in
/// canonical form: modifiers, a chord, a scroll, a menu path, a size.
pub(crate) fn check(step: &Step) -> SenseResult<String> {
    let w = word(step.action);
    let text = step.text.trim();
    let point = step.target.as_deref().is_some_and(|t| !is_ref(t));
    let needs_spot = is_click(step.action) || matches!(step.action, Set | Select | Drag);
    if needs_spot && step.target.is_none() {
        return Err(bad(format!("{w} needs ref.")));
    }
    if (on_app(step.action) || step.action == Menu) && step.target.is_some() {
        return Err(bad(format!("{w} takes no ref.")));
    }
    if point && matches!(step.action, Type | Set | Key | Select) {
        return Err(bad(format!("{w} needs an element ref, not a point.")));
    }
    match (step.action, &step.to) {
        (Drag, None) => return Err(bad("drag needs to.")),
        (Drag, _) | (_, None) => {}
        (_, Some(_)) => return Err(bad(format!("{w} takes no to."))),
    }
    let needs_text = !matches!(step.action, Scroll | Drag) && !is_click(step.action);
    if needs_text && text.is_empty() {
        return Err(bad(format!("{w} needs text.")));
    }
    Ok(match step.action {
        a if is_click(a) || a == Drag => modifier_words(&parse_modifiers(text)?),
        Type | Set if step.text.chars().count() > TEXT_MAX => {
            return Err(SenseError::new(
                TOO_LONG,
                "Type at most 2000 characters at a time.",
            ))
        }
        Type | Set => step.text.clone(),
        Key => {
            let chord = parse_chord(text)?;
            if blocked(&chord) {
                let c = chord.canonical();
                return Err(SenseError::new(BLOCKED_KEY, format!("{c} is never sent.")));
            }
            chord.canonical()
        }
        Scroll if text.is_empty() && step.target.as_deref().is_some_and(is_ref) => String::new(),
        Scroll => {
            let (dir, n) = parse_scroll(text)?;
            format!("{} {n}", dir.word())
        }
        Menu => {
            let path: Vec<&str> = text.split('>').map(str::trim).collect();
            if path.len() > 6 || path.iter().any(|p| p.is_empty()) {
                return Err(bad("A menu path is 1 to 6 names joined by >."));
            }
            path.join(" > ")
        }
        Resize => {
            let (w, h) = parse_resize(text)?;
            format!("{w}x{h}")
        }
        _ => text.to_owned(),
    })
}

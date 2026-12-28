// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What every tool of the kit writes the same way: the untrusted first
//! line, a view cut to the caps, the inputs, the errors, the meta, and
//! the scopes of the card.

use crate::screen::kit::Core;
use crate::screen::lines::{find, format_line, header, Caps, Line};
use crate::screen::{AppRef, ScreenView, ViewSource};
use crate::SenseError;
use harness_core::access::{Access, PreviewItem, Scope};
use harness_core::kits::computer_errors::BAD_INPUT;
use harness_core::Value;
use harness_core::{Remember, ScopeKind};
use harness_tools::{results::fit, ToolCtx, ToolDone};

/// The line before the first text that came from the screen (rule 27.1).
pub(crate) use harness_core::kits::computer::READ_FROM_SCREEN as FIRST;

/// A body that came from the screen or the clipboard, after its first line,
/// with its secrets hidden (rule LIV-07), and how many were. The one place
/// every such text passes through.
pub(crate) fn screen_text(body: &str) -> (String, u32) {
    let (body, hidden) = crate::watch::redact(body);
    (format!("{FIRST}\n{body}"), hidden)
}

/// The meta keys of hidden values and of the product's own overlays, when
/// there is something to say.
pub(crate) fn safety_keys(
    hidden: u32,
    overlay: &crate::watch::Overlay,
) -> Vec<(&'static str, Value)> {
    use crate::watch::Overlay;
    let mut keys = Vec::new();
    if hidden > 0 {
        keys.push(("redacted", Value::from(u64::from(hidden))));
    }
    match overlay {
        Overlay::NotTaken => {}
        Overlay::Excluded => keys.push(("overlay", Value::from("excluded"))),
        Overlay::NotExcluded(why) => {
            keys.push(("overlay", Value::from("not_excluded")));
            keys.push(("overlay_reason", Value::from(why.as_str())));
        }
    }
    keys
}

/// A call refused before it ran: its result.
pub(crate) type Refused = Box<ToolDone>;
/// A step of a call, or its refusal.
pub(crate) type Answer<T> = Result<T, Refused>;

/// Refuse with this result.
pub(crate) fn no<T>(d: ToolDone) -> Answer<T> {
    Err(Box::new(d))
}

/// A backend refusal as the call's result, code and message unchanged.
pub(crate) fn fail(e: SenseError) -> ToolDone {
    ToolDone::error(e.code, &e.message)
}

/// `computer.bad_input`.
pub(crate) fn bad(message: &str) -> ToolDone {
    ToolDone::error(BAD_INPUT, message)
}

/// An optional text field.
pub(crate) fn text(input: &Value, name: &str) -> Answer<Option<String>> {
    match input.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => no(bad(&format!("{name} must be text."))),
    }
}

/// A required text field.
pub(crate) fn needed(input: &Value, name: &str) -> Answer<String> {
    text(input, name)?.ok_or_else(|| Box::new(bad(&format!("{name} is missing."))))
}

/// An optional whole number.
pub(crate) fn whole(input: &Value, name: &str) -> Answer<Option<i64>> {
    use harness_core::value::Number;
    match input.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(Number::Unsigned(n))) => Ok(Some(i64::try_from(*n).unwrap_or(i64::MAX))),
        Some(Value::Number(Number::Signed(n))) => Ok(Some(*n)),
        Some(_) => no(bad(&format!("{name} must be a whole number."))),
    }
}

/// An optional true or false.
pub(crate) fn flag(input: &Value, name: &str) -> Answer<bool> {
    match input.get(name) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => no(bad(&format!("{name} must be true or false."))),
    }
}

/// The meta of a result: scope, backend, app, window and whether the text
/// came from the screen, then the tool's own keys.
pub(crate) fn meta(
    core: &Core,
    scope: &str,
    at: Option<(&AppRef, &str)>,
    untrusted: bool,
    own: Vec<(&str, Value)>,
) -> Value {
    let mut pairs = vec![
        ("scope", Value::from(scope)),
        ("backend", Value::from(core.desktop.backend())),
        ("untrusted", Value::from(untrusted)),
    ];
    if let Some((app, window)) = at {
        pairs.push(("app", Value::from(app.id.as_str())));
        pairs.push(("window", Value::from(window)));
    }
    pairs.extend(own);
    Value::object(pairs)
}

/// A count for the meta.
pub(crate) fn n(v: usize) -> Value {
    Value::from(v as u64)
}

/// The result with its meta.
pub(crate) fn with_meta(mut done: ToolDone, meta: Value) -> ToolDone {
    done.meta = Some(meta);
    done
}

/// Cut a text to the result cap, keeping the whole for `result_read`.
pub(crate) async fn fitted(core: &Core, cx: &ToolCtx, text: String) -> (String, bool) {
    let before = text.len();
    let out = fit(&*core.results, cx, text).await;
    let cut = out.len() < before;
    (out, cut)
}

/// The lines of a view as a read shows them (rules 6.1 to 6.4, 8.3, 8.4):
/// the header, then the lines found, capped, and what was left out. The
/// count of lines shown comes back with it.
pub(crate) fn view_body(
    view: &ScreenView,
    lines: &[Line],
    needle: Option<&str>,
    caps: Caps,
    recording: bool,
) -> (String, usize) {
    let mut out = vec![header(view)];
    if view.source == ViewSource::Recognised && lines.is_empty() {
        out.push("(no text found in the picture)".into());
        return (out.join("\n"), 0);
    }
    let picked: Vec<&Line> = match needle {
        Some(n) => find(lines, n).into_iter().map(|i| &lines[i]).collect(),
        None => lines.iter().collect(),
    };
    if let (Some(n), true) = (needle, picked.is_empty()) {
        out.push(format!(
            "No line contains \"{n}\" (of {} lines).",
            lines.len()
        ));
        return (out.join("\n"), 0);
    }
    let before = picked.len();
    let shown: Vec<&Line> = match needle.is_none() && caps.lines == 60 && before > 60 {
        true => (picked.into_iter())
            .filter(|l| l.role != "text" || l.r#ref.is_some())
            .collect(),
        false => picked,
    };
    let hide = shown.len() < before;
    let count = shown.len().min(caps.lines);
    out.extend(shown[..count].iter().map(|l| format_line(l)));
    if shown.len() > count {
        out.push(format!("({} more lines: use find)", shown.len() - count));
    }
    if hide {
        out.push("(text lines hidden: use find)".into());
    }
    let named = lines.iter().filter(|l| l.name.is_some()).count();
    let big = view.size.0 > 300 && view.size.1 > 200;
    if view.source == ViewSource::Tree && named < 5 && big && !recording {
        out.push("(this window exposes little text; allow screen recording to read it)".into());
    }
    (out.join("\n"), count)
}

/// The access of a reading tool: the screen.
pub(crate) fn screen_access(preview: Vec<PreviewItem>) -> Access {
    let scope = Scope {
        kind: ScopeKind::Screen,
        id: "apps".into(),
        label: "Your screen".into(),
    };
    access(scope, preview, true)
}

/// The access of an acting tool: one app, or the clipboard.
pub(crate) fn app_access(id: &str, label: &str, preview: Vec<PreviewItem>) -> Access {
    let scope = Scope {
        kind: ScopeKind::App,
        id: id.into(),
        label: label.into(),
    };
    access(scope, preview, false)
}

fn access(scope: Scope, preview: Vec<PreviewItem>, reversible: bool) -> Access {
    Access {
        scope,
        preview,
        reversible,
        remember: Remember::Once,
        confined: false,
        effects: None,
        also: Vec::new(),
        adds: Vec::new(),
        sensitive: false,
    }
}

/// A name the model wrote, safe to quote back: escaped, at most 120 characters.
pub(crate) fn cut_name(name: &str) -> String {
    use crate::screen::lines::{cut, escape, NAME_MAX};
    escape(&cut(name, NAME_MAX))
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fixed lists of the screen: the words of a view line, the apps that
//! are never read or take no input, the apps where typed text can run, the
//! words that mark a send, and the keys. The identifiers are those of the
//! person's desktop system; the helper holds its own copy of the excluded
//! and protected apps and of the blocked keys.

/// The 32 role words of a view line, in this order.
pub const ROLES: &[&str] = &[
    "window",
    "sheet",
    "dialog",
    "toolbar",
    "menu",
    "menuitem",
    "button",
    "link",
    "textbox",
    "checkbox",
    "radio",
    "switch",
    "slider",
    "combobox",
    "list",
    "row",
    "cell",
    "table",
    "tab",
    "tabs",
    "heading",
    "text",
    "image",
    "group",
    "region",
    "tree",
    "popup",
    "progress",
    "status",
    "split",
    "scrollbar",
    "other",
];

/// The state words of a view line, in this order.
pub const STATES: &[&str] = &[
    "disabled",
    "focused",
    "selected",
    "expanded",
    "collapsed",
    "secure",
];

/// App identifiers never read, pictured or acted on. A trailing `*` is a
/// prefix. The person can add to the list, never remove from it.
pub const EXCLUDED_BY_DEFAULT: &[&str] = &[
    "com.isonomic.*",
    "com.apple.systempreferences",
    "com.apple.keychainaccess",
    "com.apple.Passwords",
    "com.1password.*",
    "com.agilebits.*",
    "com.bitwarden.*",
    "com.lastpass.*",
    "com.dashlane.*",
    "org.keepassxc.*",
    "com.apple.wallet",
];

/// Processes that take no input: security prompts and the login window.
pub const PROTECTED_APPS: &[&str] = &[
    "com.apple.SecurityAgent",
    "com.apple.loginwindow",
    "com.apple.coreservices.uiagent",
    "com.apple.LocalAuthentication.UIAgent",
    "com.apple.systemevents.authorization",
];

/// Apps where typed text can run: terminals, editors, script runners.
pub const CODE_APPS: &[&str] = &[
    "com.apple.Terminal",
    "com.googlecode.iterm2",
    "dev.warp.*",
    "net.kovidgoyal.kitty",
    "com.github.wez.wezterm",
    "org.alacritty",
    "com.mitchellh.ghostty",
    "com.microsoft.VSCode*",
    "com.apple.dt.Xcode",
    "com.jetbrains.*",
    "dev.zed.*",
    "com.sublimetext.*",
    "com.apple.ScriptEditor2",
    "com.apple.Automator",
    "com.apple.shortcuts",
];

/// Words that mark an element as sending or deleting, in English.
pub const SEND_WORDS: &[&str] = &[
    "send", "submit", "post", "pay", "buy", "delete", "remove", "publish", "share", "confirm",
];

/// Named keys. Any single printable character is a key too.
pub const KEYS: &[&str] = &[
    "return",
    "tab",
    "space",
    "delete",
    "forward_delete",
    "escape",
    "home",
    "end",
    "pageup",
    "pagedown",
    "left",
    "right",
    "up",
    "down",
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
];

/// Chords never sent, in canonical form. A chord is blocked when it holds
/// every part of one entry.
pub const BLOCKED_KEYS: &[&str] = &[
    "cmd+tab",
    "cmd+`",
    "cmd+space",
    "cmd+ctrl+q",
    "cmd+shift+q",
    "cmd+option+escape",
    "cmd+shift+3",
    "cmd+shift+4",
    "cmd+shift+5",
    "cmd+shift+delete",
    "cmd+option+delete",
];

/// Whether `id` matches a list entry (exact, or by prefix for `*`), ASCII
/// case-insensitive.
pub fn listed(list: &[&str], id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    list.iter().any(|entry| {
        let entry = entry.to_ascii_lowercase();
        match entry.strip_suffix('*') {
            Some(prefix) => id.starts_with(prefix),
            None => id == entry,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_match_by_identifier_and_prefix() {
        assert_eq!(ROLES.len(), 32);
        assert!(listed(EXCLUDED_BY_DEFAULT, "COM.1PASSWORD.mac"));
        assert!(listed(PROTECTED_APPS, "com.apple.securityagent"));
        assert!(listed(CODE_APPS, "com.microsoft.VSCodeInsiders"));
        assert!(!listed(CODE_APPS, "com.apple.TextEdit"));
        assert!(!listed(EXCLUDED_BY_DEFAULT, "com.isonomi"));
    }
}

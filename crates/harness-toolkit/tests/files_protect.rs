// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Protected places: which paths the kits never change.

use harness_toolkit::files::protect::is_protected;

// T-PRM-18-1
#[test]
fn protected_places_by_name_and_depth() {
    let protected = [
        "Design/.git/config",
        "Design/sub/.JJ/x",
        "Design/AGENTS.md",
        "Design/sub/agents.override.MD",
        "Design/.bashrc",
        "Design/site/.ZSHRC",
        "Design/.envrc",
        "Design/.npmrc",
        "Design/.vscode/settings.json",
        "Design/.idea/workspace.xml",
        "Design/.isonomic/x",
        "Design/.ssh/id_ed25519",
        "Design/connectors.json",
        "Design/.profile",
    ];
    for p in protected {
        assert!(is_protected(p), "{p}");
    }
    let open = [
        "Design/gitignore",
        "Design/.gitignore",
        "Design/bashrc.txt",
        "Design/notes/.profile.bak",
        "Design/connectors.json.old",
        "Design/vscode/x",
        "Design",
    ];
    for p in open {
        assert!(!is_protected(p), "{p}");
    }
}

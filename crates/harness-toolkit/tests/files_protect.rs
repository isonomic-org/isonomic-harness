// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Protected places: which paths the kits never change, and the moves
//! of a file that may hold secrets, which ask every time.

mod files_common;

use files_common::*;
use harness_core::Remember;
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

#[test]
fn moving_or_trashing_a_secret_file_asks_every_time() {
    let b = bench();
    b.fs.put("f1", ".env", "KEY=1\n");
    b.fs.put("f1", "env.txt", "KEY=2\n");
    let calls = [
        (
            "move_path",
            r#"{"from":"Design/.env","to":"Design/env.txt.bak"}"#,
        ),
        (
            "move_path",
            r#"{"from":"Design/env.txt","to":"Design/.env.local"}"#,
        ),
        ("trash_path", r#"{"path":"Design/.env.local"}"#),
    ];
    for (tool, json) in calls {
        let got = b.run(tool, json);
        let access = got.access.as_ref().expect("access");
        assert!(access.sensitive, "{tool} {json}");
        assert_eq!(access.remember, Remember::Once, "{tool} {json}");
    }
    let plain = b.run(
        "move_path",
        r#"{"from":"Design/env.txt.bak","to":"Design/b.txt"}"#,
    );
    assert!(!plain.access.expect("access").sensitive);
}

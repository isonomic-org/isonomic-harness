// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Committed test data holds nothing of the machine it was written on.

use std::path::{Path, PathBuf};

/// The text that would give away a machine's own folders.
const MACHINE_PATHS: &[&str] = &["/Users/", "/home/", "C:\\"];

fn root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    here.ancestors()
        .nth(2)
        .expect("crates/<name>")
        .to_path_buf()
}

/// Every file under `dir`, at any depth.
fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        match path.is_dir() {
            true => files(&path, out),
            false => out.push(path),
        }
    }
}

/// The machine paths a text names, by line: `(line, the path)`.
fn machine_paths(text: &str) -> Vec<(usize, &'static str)> {
    let mut found = Vec::new();
    for (n, line) in text.lines().enumerate() {
        for p in MACHINE_PATHS.iter().filter(|p| line.contains(*p)) {
            found.push((n + 1, *p));
        }
    }
    found
}

// T-EVL-04-3
#[test]
fn fixtures_hold_no_machine_paths() {
    let root = root();
    let mut all = Vec::new();
    files(&root.join("fixtures"), &mut all);
    let fixtures = all.len();
    for krate in std::fs::read_dir(root.join("crates")).unwrap().flatten() {
        files(&krate.path().join("tests").join("snapshots"), &mut all);
    }
    assert!(fixtures >= 17, "only {fixtures} files under fixtures/");
    assert!(all.len() > fixtures, "no snapshot folder was found");
    let mut found = Vec::new();
    for path in &all {
        let bytes = std::fs::read(path).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        for (line, p) in machine_paths(&text) {
            found.push(format!("{}:{line} names {p}", path.display()));
        }
    }
    assert_eq!(found, Vec::<String>::new());
    // The check finds each of them.
    let text = "ok\n/Users/me/x\nC:\\temp and /home/me\n";
    assert_eq!(
        machine_paths(text),
        [(2, "/Users/"), (3, "/home/"), (3, "C:\\")]
    );
}

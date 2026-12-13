// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The source scan of `cargo xtask deps`, on text in hand: library tests
//! may not name the network or process modules, and library source may
//! not name the system clock.

#[path = "../src/scan.rs"]
mod scan;

use scan::{files, forbidden, FORBIDDEN_PATHS, TEST_FORBIDDEN};

// T-EVL-04-1
#[test]
fn deps_scan_covers_test_folders() {
    let crate_files = [
        (
            "tests/x.rs".to_owned(),
            "use std::net::TcpStream;\n".to_owned(),
        ),
        ("tests/y.rs".to_owned(), "use std::fs;\n".to_owned()),
    ];
    assert_eq!(
        files("harness-x", &crate_files, TEST_FORBIDDEN),
        ["harness-x/tests/x.rs:1 names std::net"]
    );
    let spawn = "fn f() {\n    std::process::Command::new(\"x\");\n}\n";
    assert_eq!(
        forbidden(spawn, TEST_FORBIDDEN),
        [(2, "std::process".to_owned())]
    );
    // Snapshots read and write files, and read the update switch.
    let snapshot = "fn f() { std::fs::read(\"a\"); std::env::var(\"UPDATE_SNAPSHOTS\"); }";
    assert!(forbidden(snapshot, TEST_FORBIDDEN).is_empty());
}

// T-EVL-04-2
#[test]
fn library_source_may_not_name_the_system_clock() {
    let line = "let t = std::time::SystemTime::now();";
    assert_eq!(
        forbidden(line, FORBIDDEN_PATHS),
        [(1, "std::time::SystemTime".to_owned())]
    );
    let instant = "use std::time::{Duration, Instant};";
    assert_eq!(
        forbidden(instant, FORBIDDEN_PATHS),
        [(1, "std::time::Instant".to_owned())]
    );
    // A duration is a number, not a reading of the clock.
    assert!(forbidden("use std::time::Duration;", FORBIDDEN_PATHS).is_empty());
}

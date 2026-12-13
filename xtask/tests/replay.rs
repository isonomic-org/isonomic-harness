// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Request replay against the committed digests, a fork whose parent the
//! log lacks, and every fixture run again from its own log.

#[path = "../src/replay.rs"]
mod replay;
#[path = "../src/rerun.rs"]
mod rerun;

use harness_core::*;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives one level below the root")
        .to_path_buf()
}

// T-EVL-06-1
#[test]
fn replay_digests_match_the_committed_list() {
    let committed: Vec<_> = harness_testkit::fixtures::all()
        .into_iter()
        .filter(|f| f.committed)
        .collect();
    assert!(committed.len() >= 16);
    let text = std::fs::read_to_string(root().join(replay::REQUESTS)).unwrap();
    let list = replay::parse_requests(&text).expect("the list parses");
    let mut rows = Vec::new();
    for f in &committed {
        let row = replay::replay(f);
        assert!(row.errors.is_empty(), "{}: {:?}", f.name, row.errors);
        assert_eq!(row.digest.len(), 16);
        rows.push((f.name.to_owned(), row.digest));
    }
    assert_eq!(replay::changed(&list, &rows), Vec::<String>::new());
    // Every fixture, the generated one too, has its line.
    for f in harness_testkit::fixtures::all() {
        assert!(list.contains_key(f.name), "{} is not listed", f.name);
    }
    // A changed digest is named with both values.
    let mut moved = rows.clone();
    moved[0].1 = "0000000000000000".into();
    let old = &list[committed[0].name];
    assert_eq!(
        replay::changed(&list, &moved),
        [format!(
            "{}: requests changed ({old} to 0000000000000000)",
            committed[0].name
        )]
    );
    // The command over one fixture exits 0; an unknown name exits 2.
    let one = |args: &[&str]| {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        replay::command(&root(), &args)
    };
    assert_eq!(one(&["chat-basic"]), 0);
    assert_eq!(one(&["no-such-fixture"]), 2);
    assert_eq!(one(&["--nonsense"]), 2);
}

// T-EVL-06-2
#[test]
fn replay_reports_a_missing_fork_parent() {
    let at = |seq, event| SessionEvent {
        session: SessionId::from("ses_child"),
        seq,
        at: 1_794_646_800_000,
        turn: None,
        step: None,
        event,
    };
    let start = harness_testkit::fixtures::chat_basic().events[0].clone();
    let Event::SessionStart(start) = start.event else {
        panic!("a fixture starts with session.start")
    };
    let forked = Forked {
        from: SessionId::from("ses_parent"),
        at_seq: 3,
        after_turn: None,
        reason: ForkReason::Edit,
    };
    let events = [
        at(1, Event::SessionStart(start)),
        at(2, Event::Forked(forked)),
    ];
    let sessions = replay::sessions(&events);
    assert_eq!(sessions.len(), 1);
    let result = &sessions[&SessionId::from("ses_child")];
    let err = result.as_ref().expect_err("a fork needs its parent");
    assert!(err.contains("parent"), "{err}");
    assert_eq!(err, "parent missing: ses_parent");
}

// T-EVL-07-2
#[test]
fn rerun_reproduces_every_fixture() {
    let all = harness_testkit::fixtures::all();
    let names: Vec<&str> = all.iter().map(|f| f.name).collect();
    let text = std::fs::read_to_string(root().join(rerun::RERUN)).unwrap();
    let skip = rerun::skip_list(&text, &names).expect("the list is well formed");
    let mut ran = Vec::new();
    for f in all
        .iter()
        .filter(|f| !skip.iter().any(|(n, _)| n == f.name))
    {
        assert_eq!(rerun::check(f), Ok(()), "{}", f.name);
        ran.push(f.name);
    }
    assert!(ran.contains(&"faults-model"), "{ran:?}");
    // A listed fixture is listed because it does not re-run.
    for (name, _) in &skip {
        let f = harness_testkit::fixtures::by_name(name).unwrap();
        assert!(rerun::check(&f).is_err(), "{name} re-runs; unlist it");
    }
    // What the loop writes on its own is checked: a title the log has
    // changed is found, on its line.
    let mut f = harness_testkit::fixtures::by_name("faults-model").unwrap();
    let title = f
        .events
        .iter()
        .position(|e| matches!(e.event, Event::Title(_)))
        .unwrap();
    f.events[title].event = Event::Title(Title {
        title: "ho".into(),
        source: TitleSource::Heuristic,
    });
    let err = rerun::check(&f).unwrap_err();
    assert!(err.starts_with(&format!("line {}\n", title + 2)), "{err}");
    assert!(err.contains(r#""title":"hi""#), "{err}");
    let args = ["--rerun".to_owned()];
    assert_eq!(replay::command(&root(), &args), 0);
}

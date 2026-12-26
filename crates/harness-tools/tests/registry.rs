// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Client registrations: whole or not at all, reserved and malformed
//! names refused, specs within 800 bytes.

use harness_core::future::{ready, BoxFuture};
use harness_core::*;
use harness_tools::*;
use std::sync::Arc;

struct Named(&'static str);
impl Tool for Named {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            kind: ToolKind::Engine,
            ..client(self.0, 10)
        }
    }
    fn call<'a>(&'a self, _: &'a Value, _: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        ready(ToolOutput::Done(ToolDone::ok("done")))
    }
}

/// A client spec whose canonical count is about `bytes`: name,
/// description and `null` as its schema.
fn client(name: &str, bytes: usize) -> ToolSpec {
    let fill = bytes.saturating_sub(name.len() + 4);
    ToolSpec {
        name: name.into(),
        description: "d".repeat(fill),
        input_schema: Value::Null,
        kind: ToolKind::Client,
        effects: Vec::new(),
        concurrency: Concurrency::Parallel,
        scope: None,
    }
}

fn names(r: &Registry) -> Vec<(String, bool)> {
    let engine = |s: &ToolSpec| {
        r.get(&s.name)
            .is_some_and(|e| matches!(e.handler, Handler::Engine(_)))
    };
    r.specs()
        .iter()
        .map(|s| (s.name.clone(), engine(s)))
        .collect()
}

/// A small seeded generator.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

// T-TLS-03-1
#[test]
fn refused_client_registration_changes_nothing() {
    let one = AppId::new("one");
    let mut r = Registry::new();
    r.add_engine(Arc::new(Named("read_file")));
    r.register_client(&one, vec![client("a", 50), client("b", 50)])
        .unwrap();
    let before = names(&r);
    let got = r.register_client(&one, vec![client("c", 50), client("read_file", 50)]);
    assert_eq!(got, Err(RegistryError::Taken("read_file".into())));
    assert_eq!(names(&r), before);
    let want = [("a", false), ("b", false), ("read_file", true)];
    assert_eq!(before, want.map(|(n, e)| (n.to_owned(), e)));
    // Any refused set, at any place in it, changes nothing.
    let mut rng = Rng(7);
    for _ in 0..200 {
        let mut set: Vec<ToolSpec> = (0..1 + rng.below(4))
            .map(|i| client(&format!("t{i}"), 60))
            .collect();
        let bad = match rng.below(3) {
            0 => client("read_file", 60),
            1 => client("find_tool", 60),
            _ => client("big", 801),
        };
        let at = rng.below(set.len() as u64 + 1) as usize;
        set.insert(at, bad);
        assert!(r.register_client(&one, set).is_err());
        assert_eq!(names(&r), before);
    }
}

// T-TLS-03-2
#[test]
fn reserved_names_are_refused_when_not_offered() {
    let mut r = Registry::new();
    let got = r.register_client(&AppId::new("one"), vec![client("find_tool", 50)]);
    assert_eq!(got, Err(RegistryError::Taken("find_tool".into())));
    for name in [
        "result_read",
        "connection_act",
        "now",
        "write_file",
        "skill_save",
        "show_table",
    ] {
        assert!(reserved(name), "{name}");
    }
    assert!(reserved("ask_user"));
    assert!(!reserved("ask_form"), "the apps register the ask widgets");
    assert!(!reserved("pick_color"));
}

// T-TLS-05-3
#[test]
fn client_spec_over_800_bytes_is_refused_whole() {
    let one = AppId::new("one");
    let mut r = Registry::new();
    r.register_client(&one, vec![client("a", 100)]).unwrap();
    assert_eq!(
        harness_core::offer::bytes::spec_bytes(&client("c", 801)),
        801
    );
    let got = r.register_client(&one, vec![client("b", 300), client("c", 801)]);
    assert_eq!(got, Err(RegistryError::SpecTooLarge("c".into(), 801)));
    assert_eq!(names(&r), [("a".to_owned(), false)]);
}

// T-TLS-28-1
#[test]
fn qualified_connector_names_are_refused_as_tools() {
    let mut r = Registry::new();
    for name in ["mail__send", "mail.send", "Mail", "9mail", "", "mail-send"] {
        let got = r.register_client(&AppId::new("one"), vec![client(name, 50)]);
        assert_eq!(got, Err(RegistryError::Taken(name.into())), "{name}");
    }
    assert!(client_name_ok("mail_send"));
    assert!(!client_name_ok(&"a".repeat(65)));
}

#[test]
fn findable_tools_leave_the_offered_list() {
    let mut r = Registry::new();
    r.add_engine(Arc::new(Named("list_dir")));
    r.add_engine(Arc::new(Named("write_file")));
    r.place(&["write_file".to_owned()]);
    let offered: Vec<String> = r.specs().into_iter().map(|s| s.name).collect();
    assert_eq!(offered, ["list_dir"]);
    let found = r.findable(&["write_file".to_owned(), "list_dir".to_owned()]);
    assert_eq!(found.len(), 1);
    assert_eq!(r.get("write_file").unwrap().place, Place::Findable);
}

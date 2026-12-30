// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use InsertMethod::{Element, Keys, Paste};

fn run(memory: &mut SinkMemory, app: &str, script: &[(InsertMethod, Attempt)]) -> LadderEnd {
    let order = memory.order(app, Seed::Element);
    let mut called = Vec::new();
    let end = ladder(&order, &mut |m| {
        called.push(m.clone());
        script
            .iter()
            .find(|(k, _)| *k == m)
            .map_or(Attempt::Refused, |(_, a)| *a)
    });
    assert_eq!(called, end.tried);
    if let Some((m, Attempt::Done)) = &end.last {
        memory.confirmed(app, m.clone(), 1);
    }
    end
}

/// T-DIC-15-1
#[test]
fn unconfirmed_ends_the_ladder() {
    let mut memory = SinkMemory::default();
    let script = [(Element, Attempt::Unconfirmed), (Paste, Attempt::Done)];
    let end = run(&mut memory, "com.example.editor", &script);
    assert_eq!(end.tried, [Element]);
    assert_eq!(end.last, Some((Element, Attempt::Unconfirmed)));
}

/// T-DIC-15-2
#[test]
fn refused_element_falls_to_paste_and_is_remembered() {
    let mut memory = SinkMemory::default();
    let script = [(Element, Attempt::Refused), (Paste, Attempt::Done)];
    let first = run(&mut memory, "com.example.editor", &script);
    assert_eq!(first.tried, [Element, Paste]);
    assert_eq!(first.last, Some((Paste, Attempt::Done)));
    let second = run(&mut memory, "com.example.editor", &script);
    assert_eq!(second.tried, [Paste]);
    assert_eq!(second.last, Some((Paste, Attempt::Done)));
}

#[test]
fn order_pins_seeds_and_drops_the_least_recent() {
    let mut memory = SinkMemory::default();
    assert_eq!(memory.order("a", Seed::Keys), [Keys, Element, Paste]);
    memory.confirmed("a", Paste, 5);
    memory.pin("a", Some(Keys));
    assert_eq!(memory.order("a", Seed::Element), [Keys, Element, Paste]);
    memory.pin("a", None);
    assert_eq!(memory.order("a", Seed::Element), [Paste, Element, Keys]);
    for i in 0..SinkMemory::APPS as u64 {
        memory.confirmed(&format!("app{i}"), Keys, 10 + i);
    }
    assert_eq!(memory.order("a", Seed::Element)[0], Element);
    assert_eq!(memory.order("app0", Seed::Element)[0], Keys);
    memory.clear();
    assert_eq!(memory.order("app0", Seed::Element)[0], Element);
    let none = ladder(&[], &mut |_| Attempt::Done);
    assert!(none.tried.is_empty() && none.last.is_none());
}

/// T-DIC-18-2
#[test]
fn refusal_order_is_fixed() {
    let mut f = RefusalFacts {
        secure: true,
        protected: true,
        takes_text: true,
        may_read: true,
        may_post: false,
        element_settable: false,
    };
    assert_eq!(refusal_order(&f), Some(errors::TYPING_SECURE_FIELD));
    f.secure = false;
    assert_eq!(refusal_order(&f), Some(errors::TYPING_PROTECTED_APP));
    f.protected = false;
    assert_eq!(refusal_order(&f), Some(errors::SENSES_NOT_PERMITTED));
    f.takes_text = false;
    assert_eq!(refusal_order(&f), Some(errors::TYPING_NO_FIELD));
    f.takes_text = true;
    f.may_post = true;
    assert_eq!(refusal_order(&f), None);
}

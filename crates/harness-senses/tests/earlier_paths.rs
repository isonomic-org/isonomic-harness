// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Code written against the earlier paths of the sink and the dictation
//! rules still compiles: each resolves to the item of `dictation`.

#![allow(deprecated)]

use harness_senses::dictation;
use std::any::TypeId;

fn same<A: 'static, B: 'static>() -> bool {
    TypeId::of::<A>() == TypeId::of::<B>()
}

#[test]
fn the_root_re_exports_are_the_sinks_types() {
    use harness_senses as s;
    assert!(same::<s::AppRef, dictation::sink::AppRef>());
    assert!(same::<s::Focus, dictation::sink::Focus>());
    assert!(same::<s::InsertMethod, dictation::sink::InsertMethod>());
    assert!(same::<s::Inserted, dictation::sink::Inserted>());
    assert!(same::<s::ScriptedSink, dictation::sink::ScriptedSink>());
    let sink: Box<dyn s::TextSink> = Box::new(s::ScriptedSink::new());
    let _: Box<dyn dictation::sink::TextSink> = sink;
}

#[test]
fn the_sink_module_resolves() {
    use harness_senses::sink;
    assert!(same::<sink::Focus, dictation::sink::Focus>());
    assert!(same::<sink::SinkError, dictation::sink::SinkError>());
    assert!(same::<
        sink::contract::Scripted,
        dictation::sink::contract::Scripted,
    >());
    assert_eq!(sink::contract::CASES, dictation::sink::contract::CASES);
}

#[test]
fn the_dictate_module_resolves() {
    use harness_senses::dictate;
    assert!(same::<dictate::Style, harness_core::capture::Style>());
    assert_eq!(
        dictate::join(&["one", "two"]),
        dictation::join(&["one", "two"])
    );
    let text = "a\tb";
    assert_eq!(
        dictate::deliverable(text, &dictate::Style::Literal),
        dictation::deliverable(text, &dictate::Style::Literal)
    );
    let _: fn(&str, &dictation::Rules<'_>) -> String = dictate::polish;
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The schema revision of a log file and the schema split into parts.

mod common;

use harness_core::*;
use harness_testkit::schema_check;

fn events(text: &str) -> Vec<SessionEvent> {
    let lines = text.lines().skip(1);
    lines.map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn line(json: &str) -> SessionEvent {
    serde_json::from_str(json).unwrap()
}

#[test]
fn f1_header_revision_is_lowest_that_covers() {
    // No event: revision 1, this build's version and format.
    let empty = LogHeader::for_events(&[]);
    assert_eq!(
        (empty.format.as_str(), empty.version, empty.revision),
        (LOG_FORMAT, SCHEMA_VERSION, 1)
    );
    // The writer's own revision is 15; only the header rule keeps old
    // files at 1.
    assert_eq!(SCHEMA_REVISION, 15);
    assert_eq!(LogHeader::current().revision, SCHEMA_REVISION);
    // Events of revision 1 alone give 1; a fixture holding a later item
    // (a summary's carried turns, a capture) gives that item's.
    let mut old = 0;
    for (name, text) in common::committed() {
        let all = events(&text);
        let want = all.iter().map(Revised::revision).max().unwrap();
        assert_eq!(LogHeader::for_events(&all).revision, want, "{name}");
        old += usize::from(want == 1);
    }
    assert!(old >= 17, "{old} fixtures of revision 1");
    // A type this build does not know was written by a newer revision.
    let unknown = line(r#"{"session":"ses_1","seq":2,"at":1,"type":"future.thing","n":1}"#);
    assert_eq!(unknown.revision(), SCHEMA_REVISION);
    let start = line(
        r#"{"session":"ses_1","seq":1,"at":1,"type":"session.start","class":"interactive","app":"chat","principal":{"kind":"user"},"preset":{"id":"chat","version":1}}"#,
    );
    assert_eq!(start.revision(), 1);
    let mixed = [start.clone(), unknown];
    assert_eq!(LogHeader::for_events(&mixed).revision, 15);
    // A reply saved while it streams, and one a restart cut off, are 7.
    let partial = line(
        r#"{"session":"ses_1","seq":3,"at":1,"type":"assistant.partial","content":[{"type":"text","text":"1, 2"}]}"#,
    );
    assert_eq!(partial.revision(), 7);
    let cut = line(
        r#"{"session":"ses_1","seq":4,"at":1,"type":"assistant","content":[],"stop":"interrupted","stream":[]}"#,
    );
    assert_eq!(cut.revision(), 7);
    // The browser control event is revision 8.
    let control = line(
        r#"{"session":"ses_1","seq":3,"at":1,"type":"browser.person_control","page":"p1","on":true}"#,
    );
    assert_eq!(control.revision(), 8);
    // Memory off at creation, the block's layout, the instruction files
    // and a skill the person started are revision 9.
    let off = line(
        r#"{"session":"ses_1","seq":1,"at":1,"type":"session.start","class":"interactive","app":"chat","principal":{"kind":"user"},"preset":{"id":"chat","version":1},"memory_off":true}"#,
    );
    assert_eq!(off.revision(), 9);
    let layout = line(
        r#"{"session":"ses_1","seq":3,"at":1,"type":"system","origin":"context","text":"","memory_layout":{"entries":1,"bytes":90}}"#,
    );
    assert_eq!(layout.revision(), 9);
    let notes = line(
        r#"{"session":"ses_1","seq":3,"at":1,"type":"system","origin":"context","text":"","context":{"date":"","time_zone":"","language":"","instructions":[{"folder":"Design","name":"AGENTS.md","bytes":9,"shown":9,"hash":"aa"}]}}"#,
    );
    assert_eq!(notes.revision(), 9);
    let skill = line(
        r#"{"session":"ses_1","seq":3,"at":1,"type":"user","content":[{"type":"skill","name":"fix-tests","root":"bundled","hash":"h1","part":1,"parts":2,"text":"Skill"}]}"#,
    );
    assert_eq!(skill.revision(), 9);
    // A reply step for a model that reads images is revision 12.
    let step = |vision: &str| {
        line(&format!(
            r#"{{"session":"ses_1","seq":4,"at":1,"turn":"trn_1","step":"stp_1","type":"step.start","purpose":"reply","model":"local:small","params":{{"max_output_tokens":10,"reasoning":"off"}},"tools":[]{vision}}}"#
        ))
    };
    assert_eq!(step("").revision(), 1);
    assert_eq!(step(r#","vision":true"#).revision(), 12);
    // The process events are revision 5.
    let ended = line(
        r#"{"session":"ses_1","seq":3,"at":1,"type":"process.ended","process":"p1","code":0,"reason":"exit"}"#,
    );
    assert_eq!(ended.revision(), 5);
    // The scope kinds of the senses and the memory store are revision 4.
    for kind in [ScopeKind::Screen, ScopeKind::App, ScopeKind::Store] {
        assert_eq!(kind.revision(), 4);
    }
    assert_eq!(LogHeader::for_events(&mixed[..1]).revision, 1);
    // A session that frames outside content says so from revision 4.
    let framed = line(
        r#"{"session":"ses_1","seq":1,"at":1,"type":"session.start","class":"interactive","app":"chat","principal":{"kind":"user"},"preset":{"id":"chat","version":1},"outside_frame":true}"#,
    );
    assert_eq!(framed.revision(), 4);
    // One carried turn in a summary needs revision 2; a summary without
    // one does not.
    let summary = |carry: &str| {
        line(&format!(
            r#"{{"session":"ses_1","seq":9,"at":1,"type":"compacted","through_seq":8,"summary":{{"text":"Earlier.","turns":["trn_1","trn_2"]{carry}}},"tokens_before":900,"tokens_after":300}}"#
        ))
    };
    assert_eq!(summary("").revision(), 1);
    let carried = summary(r#","carry":["trn_2"]"#);
    assert_eq!(carried.revision(), 2);
    assert_eq!(LogHeader::for_events(&[start.clone(), carried]).revision, 2);
    // A wait the model server asked for, on an attempt or a turn end.
    let attempt = |wait: &str| {
        line(&format!(
            r#"{{"session":"ses_1","seq":5,"at":1,"turn":"trn_1","step":"stp_1","type":"attempt","outcome":"error","error":{{"code":"model.rate_limited","message":"Slow down.","transient":true{wait}}},"retry":1,"will_retry":true}}"#
        ))
    };
    assert_eq!(attempt("").revision(), 1);
    assert_eq!(attempt(r#","retry_after_ms":3000"#).revision(), 2);
    let end = |wait: &str| {
        line(&format!(
            r#"{{"session":"ses_1","seq":6,"at":1,"turn":"trn_1","type":"turn.end","stop":"failed","steps":1,"duration_ms":5,"usage":{{"input_tokens":0,"output_tokens":0}},"error":{{"code":"model.overloaded","message":"Busy."{wait}}}}}"#
        ))
    };
    assert_eq!(end("").revision(), 1);
    assert_eq!(end(r#","retry_after_ms":500"#).revision(), 2);
    let info = ErrorInfo::transient("model.overloaded", "Busy.").retry_after(500);
    assert_eq!((info.retry_after_ms, info.revision()), (Some(500), 2));
    assert_eq!(ErrorInfo::new("x.y", "z").revision(), 1);
}

#[test]
fn a_capture_or_its_scopes_need_revision_3() {
    let text = common::committed();
    let (_, text) = text.iter().find(|(n, _)| n == "dictation.jsonl").unwrap();
    let schema = common::bundle(JSON_SCHEMA, SCHEMA_PARTS);
    let mut seen = std::collections::BTreeSet::new();
    for (e, l) in events(text).iter().zip(text.lines().skip(1)) {
        let name = e.event.type_name();
        let capture = name.starts_with("capture.") || name == "transcript";
        assert_eq!(e.revision(), if capture { 3 } else { 1 }, "{name}");
        if capture {
            assert_eq!((&e.turn, &e.step), (&None, &None), "{l}");
            seen.insert(name.to_owned());
            // An older reader keeps it as an unknown event, whole.
            let older = l.replacen(name, "later.type", 1);
            let kept = line(&older);
            assert!(matches!(kept.event, Event::Unknown(_)));
            assert_eq!(kept.seq, e.seq);
        }
    }
    assert_eq!(seen.len(), 4);
    let ask = |kind: &str| {
        line(&format!(
            r#"{{"session":"ses_1","seq":9,"at":1,"type":"approval.request","approval":"apv_1","summary":"x","rule":"grant","scope":{{"kind":"{kind}","id":"mic","label":"The microphone"}}}}"#
        ))
    };
    assert_eq!(ask("folder").revision(), 1);
    assert_eq!((ask("audio").revision(), ask("typing").revision()), (3, 3));
    // Open values are typed; the schema names what producers write.
    let end = r#"{"session":"ses_1","seq":9,"at":1,"type":"capture.end","capture":"cap_1","reason":"REASON","duration_ms":9,"speech_ms":0,"segments":0}"#;
    let check = |l: &str| schema_check::check(&schema, &serde_json::from_str(l).unwrap());
    assert_eq!(check(&end.replace("REASON", "limit")), Ok(()));
    assert!(check(&end.replace("REASON", "bored")).is_err());
    match line(&end.replace("REASON", "bored")).event {
        Event::CaptureEnd(e) => assert_eq!(e.reason, capture::CaptureStop::Other("bored".into())),
        other => panic!("{other:?}"),
    }
}

#[test]
fn revision_7_items_match_the_schema_and_older_readers_keep_them() {
    let schema = common::bundle(JSON_SCHEMA, SCHEMA_PARTS);
    let check = |l: &str| schema_check::check(&schema, &serde_json::from_str(l).unwrap());
    let partial = r#"{"session":"ses_1","seq":3,"at":1,"turn":"trn_1","step":"stp_1","type":"assistant.partial","content":[{"type":"text","text":"1, 2"}]}"#;
    let cut = r#"{"session":"ses_1","seq":4,"at":1,"turn":"trn_1","step":"stp_1","type":"assistant","content":[{"type":"text","text":"1, 2"}],"stop":"interrupted","stream":[[0,4,3000]]}"#;
    let moved_on = r#"{"session":"ses_1","seq":5,"at":1,"turn":"trn_1","step":"stp_1","type":"answer","question":"qst_1","skipped":true,"reason":"moved_on","by":{"scope":"host"}}"#;
    for l in [partial, cut, moved_on] {
        assert_eq!(check(l), Ok(()), "{l}");
        assert_eq!(line(l).revision(), 7);
        // Written back byte for byte.
        assert_eq!(serde_json::to_string(&line(l)).unwrap(), l);
    }
    // An older reader keeps the save as an unknown event, whole.
    let older = line(&partial.replacen("assistant.partial", "later.type", 1));
    assert!(matches!(older.event, Event::Unknown(_)));
    // A skip without a reason is revision 1, as before.
    let skipped = moved_on.replace(r#","reason":"moved_on""#, "");
    assert_eq!(line(&skipped).revision(), 1);
}

#[test]
fn f2_schema_parts_bundle_without_duplicates() {
    let files: Vec<&str> = SCHEMA_PARTS.iter().map(|(file, _)| *file).collect();
    assert_eq!(
        files,
        [
            "events-session.v1.json",
            "events-turn.v1.json",
            "events-tool.v1.json",
            "blocks.v1.json",
            "capture.v1.json",
            "capture-dictation.v1.json",
            "process.v1.json",
            "browser.v1.json",
            "agents.v1.json",
            "feedback.v1.json",
        ]
    );
    let schema = common::bundle(JSON_SCHEMA, SCHEMA_PARTS);
    // Every name is defined once: the bundle holds as many as the files.
    let count = |text: &str| {
        let v: serde_json::Value = serde_json::from_str(text).unwrap();
        v["$defs"].as_object().unwrap().len()
    };
    let parts: usize = SCHEMA_PARTS.iter().map(|(_, text)| count(text)).sum();
    let defs = schema["$defs"].as_object().unwrap();
    assert_eq!(defs.len(), count(JSON_SCHEMA) + parts);
    // Every reference resolves inside the bundle.
    let refs = common::refs(&schema);
    assert!(refs.len() > 50, "{}", refs.len());
    for r in refs {
        let name = r.strip_prefix("#/$defs/").unwrap_or_else(|| panic!("{r}"));
        assert!(defs.contains_key(name), "{r} does not resolve");
    }
    // Each part names itself and keeps the draft of the root.
    for (file, text) in SCHEMA_PARTS {
        let v: serde_json::Value = serde_json::from_str(text).unwrap();
        assert!(v["$id"].as_str().unwrap().ends_with(&format!("/{file}")));
        assert_eq!(v["$schema"], "https://json-schema.org/draft/2020-12/schema");
        assert!(v["title"].is_string(), "{file}");
    }
    // No event is defined in the root any more.
    let root: serde_json::Value = serde_json::from_str(JSON_SCHEMA).unwrap();
    assert!(EVENT_TYPES.iter().all(|t| root["$defs"].get(*t).is_none()));
    // A name defined twice is refused, by both bundlers.
    let twice = [("again.v1.json", r#"{"$defs":{"uint":{}}}"#)];
    let caught = std::panic::catch_unwind(|| common::bundle(JSON_SCHEMA, &twice));
    assert!(caught.is_err());
    assert!(schema_check::bundle(JSON_SCHEMA, &twice).is_err());
    // The testkit's bundle is the same document.
    assert_eq!(
        schema_check::bundle(JSON_SCHEMA, SCHEMA_PARTS),
        Ok(schema.clone())
    );
    assert_eq!(schema_check::event_schema(), schema);
}

#[test]
fn f3_bundled_schema_accepts_every_fixture() {
    let schema = common::bundle(JSON_SCHEMA, SCHEMA_PARTS);
    let mut checked = 0;
    for (name, text) in common::committed() {
        for (n, line) in text.lines().enumerate().skip(1) {
            let value: serde_json::Value = serde_json::from_str(line).unwrap();
            if let Err(errors) = schema_check::check(&schema, &value) {
                panic!("{name} line {}: {errors:?}", n + 1);
            }
            checked += 1;
        }
    }
    assert!(checked > 500, "{checked}");
    // The revision-2 items validate, and are typed.
    let lines = [
        r#"{"session":"ses_1","seq":9,"at":1,"type":"compacted","through_seq":8,"summary":{"text":"Earlier.","turns":["trn_1"],"carry":["trn_1"]},"tokens_before":900,"tokens_after":300}"#,
        r#"{"session":"ses_1","seq":5,"at":1,"type":"attempt","outcome":"error","error":{"code":"model.rate_limited","message":"Slow down.","transient":true,"retry_after_ms":3000},"will_retry":true}"#,
    ];
    for line in lines {
        let value: serde_json::Value = serde_json::from_str(line).unwrap();
        assert_eq!(schema_check::check(&schema, &value), Ok(()), "{line}");
        let event: SessionEvent = serde_json::from_str(line).unwrap();
        assert_eq!(serde_json::to_string(&event).unwrap(), line);
        let wrong = line
            .replace("3000", "\"soon\"")
            .replace(r#"["trn_1"]}"#, "7}");
        let value: serde_json::Value = serde_json::from_str(&wrong).unwrap();
        assert!(schema_check::check(&schema, &value).is_err(), "{wrong}");
    }
    // And it still refuses what the single file refused.
    let bad = r#"{"session":"ses_1","seq":1,"at":1,"type":"title","title":"x","source":"guess"}"#;
    let value: serde_json::Value = serde_json::from_str(bad).unwrap();
    assert!(schema_check::check(&schema, &value).is_err());
}

#[test]
fn f5_old_logs_decode() {
    for (name, text) in common::committed() {
        let first = text.lines().next().unwrap();
        let header: LogHeader = serde_json::from_str(first).unwrap();
        assert_eq!(header.check(), Ok(()), "{name}");
        // Fixtures written after a later revision began may carry it.
        let want = match name.as_str() {
            "summary-prefix.jsonl" | "retry-overflow.jsonl" => 2,
            "dictation.jsonl" => 3,
            "senses-screen.jsonl" | "senses-picture.jsonl" => 4,
            "kits-shell-input.jsonl" => 5,
            "reply-cut.jsonl" => 7,
            "browser-control.jsonl" => 8,
            "memory-context.jsonl" | "memory-forget.jsonl" | "session-search-this.jsonl" => 9,
            "rewind.jsonl" | "delegate-basic.jsonl" | "delegate-child.jsonl" => 10,
            "documents-artifact.jsonl" => 11,
            "media-attach-image.jsonl" => 11,
            "senses-picture-vision.jsonl" => 12,
            "senses-glance.jsonl" => 13,
            "senses-meeting.jsonl" => 14,
            "senses-dictation.jsonl" | "senses-dictation-polish.jsonl" => 15,
            _ => 1,
        };
        assert_eq!(header.revision, want, "{name}");
        let all = events(&text);
        assert!(!all.iter().any(|e| matches!(e.event, Event::Unknown(_))));
        // Written again by the header rule, the file is the same bytes.
        assert_eq!(LogHeader::for_events(&all), header, "{name}");
        let mut again = serde_json::to_string(&LogHeader::for_events(&all)).unwrap();
        again.push('\n');
        for e in &all {
            again.push_str(&serde_json::to_string(e).unwrap());
            again.push('\n');
        }
        assert!(again == text, "{name} does not encode back byte for byte");
    }
}

#[test]
fn the_agent_items_are_revision_ten() {
    let schema = common::bundle(JSON_SCHEMA, SCHEMA_PARTS);
    let check = |l: &str| schema_check::check(&schema, &serde_json::from_str(l).unwrap());
    let lines = [
        r#"{"session":"ses_2","seq":1,"at":1,"type":"session.start","class":"delegated","app":"chat","principal":{"kind":"user"},"preset":{"id":"delegate","version":1},"parent":{"session":"ses_1","call":"cal_1"},"flags":{"private":true},"depth":1}"#,
        r#"{"session":"ses_1","seq":2,"at":1,"type":"session.status","status":"active","mode":"plan"}"#,
        r#"{"session":"ses_1","seq":3,"at":1,"turn":"trn_1","type":"system","origin":"notice","text":"Background command p1 ended: exit 0.","untrusted":true}"#,
        r#"{"session":"ses_3","seq":2,"at":1,"type":"forked","from":"ses_1","at_seq":1,"reason":"rewind"}"#,
        r#"{"session":"ses_3","seq":3,"at":1,"type":"session.rewind","rewind":"rwd_0001","before":"trn_2","what":"both","from":"ses_1","undone":["cal_3"],"kept":1,"by":{"scope":"shell"}}"#,
    ];
    for l in lines {
        assert_eq!(check(l), Ok(()), "{l}");
        assert_eq!(line(l).revision(), 10, "{l}");
        assert_eq!(serde_json::to_string(&line(l)).unwrap(), l);
    }
}

#[test]
fn the_kit_items_are_revision_eleven() {
    let schema = common::bundle(JSON_SCHEMA, SCHEMA_PARTS);
    let check = |l: &str| schema_check::check(&schema, &serde_json::from_str(l).unwrap());
    let lines = [
        r#"{"session":"ses_1","seq":2,"at":1,"turn":"trn_1","type":"user","content":[{"type":"attachment","blob":"blb_1","name":"receipt.png","media_type":"image/png","bytes":2097152,"text":"TOTAL 42.10","width":1200,"height":1600}]}"#,
    ];
    for l in lines {
        assert_eq!(check(l), Ok(()), "{l}");
        assert_eq!(line(l).revision(), 11, "{l}");
        assert_eq!(serde_json::to_string(&line(l)).unwrap(), l);
    }
}

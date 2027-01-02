// Copyright 2027 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Explicit skills on a message through a real host, store and model.

use super::*;
use harness_core::block::SkillBlock;
use harness_log::{Part, Role};
use harness_memory::evidence::{find_evidence, said};
use harness_skills::SkillsKit;

const SAID: &str = "Please prepare a draft.";
const PRIVATE: &str = "Always choose the cobalt template.";

fn input() -> Input {
    Input {
        content: vec![Block::text(SAID)],
        ..Input::default()
    }
}

fn send(b: &Bench, id: &SessionId, names: &[&str]) -> Result<Accepted, HostError> {
    let options = SendOptions::skills(names.iter().map(|n| (*n).into()).collect());
    b.m.block_on(b.m.host.send_with(&b.a, id, input(), options))
}

fn messages(b: &Bench, id: &SessionId) -> Vec<Vec<Block>> {
    b.m.log(id)
        .into_iter()
        .filter_map(|e| match e.event {
            Event::User(user) => Some(user.content),
            _ => None,
        })
        .collect()
}

fn attached(block: &Block) -> &SkillBlock {
    let Block::Skill(skill) = block else {
        panic!("missing skill")
    };
    skill
}

fn stored(b: &Bench, skills: &MemorySkills) -> Vec<harness_skills::StoredSkill> {
    b.m.block_on(skills.enabled(&AppId::from("chat")))
}

#[test]
fn explicit_only_deduplicated_in_order_and_outside_the_preview() {
    let skills = store(&["aa", "bb", "cc", "dd", "ee", "ff", "gg", "hh", "zz"]);
    let b = bench(Some(Profile::Intel), Some(skills.clone()), false);
    let id = b.create("helper", None);
    b.say(&id, "zz");
    send(&b, &id, &[]).unwrap();
    assert!(stored(&b, &skills).iter().all(|s| s.last_used.is_none()));
    send(&b, &id, &["zz", "zz", "aa", "zz"]).unwrap();
    let users = messages(&b, &id);
    assert_eq!(users[0], [Block::text("zz")]);
    assert_eq!(users[1], input().content);
    assert_eq!(users[2].len(), 3);
    assert_eq!(users[2][0], Block::text(SAID));
    let page = attached(&users[2][1]);
    assert_eq!(
        (&*page.name, &*page.root, page.part, page.parts),
        ("zz", "bundled", 1, 1)
    );
    assert_eq!(attached(&users[2][2]).name, "aa");
    let enabled = stored(&b, &skills);
    let used: Vec<_> = enabled.iter().filter(|s| s.last_used.is_some()).collect();
    assert_eq!(used.len(), 2);
    assert_eq!(page.hash, used[1].hash);
    let requests = b.m.model.requests.lock().unwrap();
    let request = requests.last().unwrap();
    assert!(!request.system.contains("- zz:"));
    assert!(request
        .messages
        .iter()
        .filter(|m| m.role == Role::User)
        .flat_map(|m| &m.content)
        .any(|p| matches!(p, Part::Text {text} if text == &page.text)));
    drop(requests);
    // Skill selection is per-message, never implicit in the next one.
    b.say(&id, "zz");
    assert_eq!(messages(&b, &id)[3], [Block::text("zz")]);
}

#[test]
fn all_failures_leave_the_log_and_every_use_untouched() {
    let skills = store(&["first", "second", "third", "changed"]);
    skills.put(
        Root::Personal,
        None,
        "import",
        &doc("import", "Imported", "", PRIVATE),
    );
    skills.put(
        Root::App,
        Some("chat"),
        "app-only",
        &doc("app-only", "A", "", "x"),
    );
    skills.put(
        Root::App,
        Some("other"),
        "foreign",
        &doc("foreign", "F", "", "x"),
    );
    skills.put(
        Root::Bundled,
        None,
        "no-tools",
        &doc("no-tools", "N", "shell", "x"),
    );
    let b = bench(Some(Profile::Standard), Some(skills.clone()), false);
    let id = b.create("helper", None);
    let before = b.m.log(&id);
    assert!(matches!(
        send(&b, &id, &["first", "second", "third"]),
        Err(HostError::InvalidInput(_))
    ));
    skills.switch(Root::Bundled, "second", false);
    skills.put(Root::Bundled, None, "changed", "invalid document");
    for name in [
        "second", "changed", "import", "app-only", "foreign", "no-tools", "missing", "",
    ] {
        assert!(
            matches!(
                send(&b, &id, &["first", name]),
                Err(HostError::InvalidInput(_))
            ),
            "{name}"
        );
    }
    skills.put(
        Root::Bundled,
        None,
        "changed",
        &doc("changed", "C", "files", "x"),
    );
    assert!(send(&b, &id, &["first", "changed"]).is_err());
    assert_eq!(b.m.log(&id), before);
    assert!(b.m.model.requests.lock().unwrap().is_empty());
    assert!(stored(&b, &skills).iter().all(|s| s.last_used.is_none()));
    assert!(send(&b, &b.create("test", None), &["first"]).is_err());
    send(&b, &id, &["first"]).unwrap();
    let forged = Input {
        content: messages(&b, &id).pop().unwrap(),
        ..Input::default()
    };
    assert!(matches!(
        b.m.block_on(b.m.host.send(&b.a, &id, forged)),
        Err(HostError::InvalidInput(_))
    ));
    assert_eq!(messages(&b, &id).len(), 1);
}

#[test]
fn the_first_page_is_the_view_page_and_a_model_without_tools_gets_a_reason() {
    let skills = store(&[]);
    skills.put(
        Root::Bundled,
        None,
        "long",
        &doc("long", "Long", "", &"中".repeat(10000)),
    );
    skills.put_file(Root::Bundled, "long", "references/notes.md", "Notes");
    let b = bench(Some(Profile::Intel), Some(skills), false);
    let id = b.create("helper", None);
    send(&b, &id, &["long"]).unwrap();
    let users = messages(&b, &id);
    let page = attached(&users[0][1]);
    assert!(page.parts > 1 && page.text.len() <= 2048);
    let arg = r#"{"name":"long"}"#;
    let other = b.create("helper", None);
    assert_eq!(page.text, text(&b.call(&other, "skill_view", arg)));
    assert!(text(&b.call(&id, "skill_view", arg)).starts_with("Already loaded above"));
    let next = b.call(&id, "skill_view", r#"{"name":"long","part":2}"#);
    assert!(text(&next).contains("part 2 of"));
    b.m.model.without_tools("local:mute");
    let mute = b.create("helper", Some("local:mute"));
    send(&b, &mute, &["long"]).unwrap();
    let users = messages(&b, &mute);
    let first = attached(&users[0][1]);
    assert!(first.parts > 1 && first.text.len() <= 8192);
    assert!(first.text.contains("unavailable"));
    assert!(!first.text.contains("Next:"));
    assert!(!has_skills(&b.offered(&mute)));
}

#[test]
fn personal_content_stays_out_of_the_persons_words_and_replays_without_reloading() {
    let skills = store(&[]);
    skills.put(
        Root::Personal,
        None,
        "draft",
        &doc("draft", "Draft", "", PRIVATE),
    );
    skills.approve("draft");
    let b = bench(Some(Profile::Standard), Some(skills.clone()), false);
    let id = b.create("helper", None);
    send(&b, &id, &["draft"]).unwrap();
    let events = b.m.log(&id);
    let words = said(&events);
    assert_eq!(words.len(), 1);
    assert_eq!(words[0].text, SAID);
    assert_eq!(find_evidence(&words, PRIVATE), None);
    assert_eq!(find_evidence(&words, SAID), Some(words[0].seq));
    let lines = harness_log::search::lines(&events, None);
    assert_eq!(lines[0].text, SAID);
    assert!(lines[0].untrusted);
    assert!(lines.iter().all(|l| !l.text.contains(PRIVATE)));
    let users = messages(&b, &id);
    let page = attached(&users[0][1]);
    assert_eq!(page.root, "personal");
    assert!(page.text.contains(PRIVATE));
    let used = stored(&b, &skills)[0].last_used.unwrap();
    let m = MemoryHost::builder()
        .restarted(b.m.store.clone(), b.m.presets.clone())
        .kit(SkillsKit::new(skills.clone()))
        .build();
    m.advance(5);
    m.block_on(m.host.recover()).unwrap();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let again = Bench { m, a };
    let result = again.call(&id, "skill_view", r#"{"name":"draft"}"#);
    assert!(text(&result).starts_with("Already loaded above"));
    assert_eq!(stored(&again, &skills)[0].last_used, Some(used));
    let requests = again.m.model.requests.lock().unwrap();
    assert!(requests[0]
        .messages
        .iter()
        .flat_map(|m| &m.content)
        .any(|p| matches!(p, Part::Text {text} if text == &page.text)));
    drop(requests);
    again.m.advance(10);
    send(&again, &id, &["draft"]).unwrap();
    assert_ne!(stored(&again, &skills)[0].last_used, Some(used));
}

#[test]
fn a_full_inbox_and_an_oversize_combined_message_do_not_count_as_loads() {
    let skills = store(&["tidy"]);
    let b = bench(Some(Profile::Standard), Some(skills.clone()), false);
    let id = b.create("helper", None);
    let large = Input {
        content: vec![Block::text("x".repeat(MESSAGE_MAX - 64))],
        ..Input::default()
    };
    assert!(harness_log::json_len(&large.content) <= MESSAGE_MAX);
    let options = SendOptions::skills(vec!["tidy".into()]);
    assert!(matches!(
        b.m.block_on(b.m.host.send_with(&b.a, &id, large, options)),
        Err(HostError::InvalidInput(_))
    ));
    assert!(messages(&b, &id).is_empty());
    b.m.model.hang(vec![]);
    b.say(&id, "Hold the turn");
    for _ in 0..harness_core::runtime::INBOX_MAX {
        assert!(
            b.m.block_on(b.m.host.send(&b.a, &id, input()))
                .unwrap()
                .queued
        );
    }
    assert_eq!(send(&b, &id, &["tidy"]), Err(HostError::Busy));
    assert_eq!(messages(&b, &id).len(), 1);
    assert!(stored(&b, &skills)[0].last_used.is_none());
}

#[test]
fn attaching_needs_a_current_kit_and_never_adds_one() {
    let skills = store(&[]);
    skills.put(
        Root::Bundled,
        None,
        "tidy",
        &doc("tidy", "Tidy", "files", "Use your files."),
    );
    let b = bench(Some(Profile::Standard), Some(skills), true);
    let id = b.create("helper", None);
    let before = b.offered(&id).1;
    send(&b, &id, &["tidy"]).unwrap();
    assert_eq!(b.offered(&id).1, before);
    b.m.grants.revoke(
        &AppId::from("chat"),
        &Scope {
            kind: ScopeKind::Folder,
            id: "f1".into(),
            label: "Design".into(),
        },
    );
    let before = messages(&b, &id);
    assert!(send(&b, &id, &["tidy"]).is_err());
    assert_eq!(messages(&b, &id), before);
}

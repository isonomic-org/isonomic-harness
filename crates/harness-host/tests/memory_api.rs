// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The host's memory calls, for the person's memory page and for apps:
//! list, get, put, pin, forget and reset, each scoped per app. The shell
//! reaches every memory; an app its own and, with the grant, the user's;
//! another app's ids answer not found. Every put passes the never-store
//! detectors, and the audit never holds a memory's text.

use harness_core::*;
use harness_host::*;
use harness_memory::{MemoryKind, Origin, Place};

struct Bench {
    m: MemoryHost,
    shell: Caller,
    chat: Caller,
    docs: Caller,
}

fn bench() -> Bench {
    let m = MemoryHost::new();
    let shell = m.caller(&m.shell_token());
    let chat = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let docs = m.caller(&m.app_token("docs", AppKind::ThirdParty));
    Bench {
        m,
        shell,
        chat,
        docs,
    }
}

fn grant(b: &Bench, app: &str, user: UserMemory) {
    let g = MemoryGrant { user, app: true };
    b.m.scopes.set_memory(&AppId::from(app), Some(g));
}

fn put(scope: MemoryScope, text: &str) -> MemoryPut {
    MemoryPut {
        id: None,
        text: text.into(),
        kind: MemoryKind::Fact,
        scope,
        app: None,
        agent: None,
        container: None,
    }
}

fn code<T: std::fmt::Debug>(r: Result<T, HostError>) -> String {
    match r {
        Err(HostError::Memory { code, .. }) => code,
        other => format!("{other:?}"),
    }
}

#[test]
fn the_person_writes_and_every_granted_app_reads_the_users_memory() {
    let b = bench();
    let saved =
        b.m.block_on(
            b.m.host
                .memory_put(&b.shell, put(MemoryScope::User, "Is vegetarian.")),
        )
        .unwrap();
    assert_eq!(saved.op, MemoryOp::Created);
    assert_eq!(saved.memory.origin, Origin::Person);
    assert_eq!(saved.memory.place, Place::user());
    // Without a grant an app reads nothing.
    let none = b.m.host.memory_list(&b.chat, MemoryQuery::default());
    assert_eq!(code(b.m.block_on(none)), "memory.off");
    grant(&b, "chat", UserMemory::Read);
    let listed =
        b.m.block_on(b.m.host.memory_list(&b.chat, MemoryQuery::default()));
    let texts: Vec<String> = listed.unwrap().into_iter().map(|m| m.text).collect();
    assert_eq!(texts, ["Is vegetarian."]);
    // A read grant writes nothing there; read-write does.
    let refused =
        b.m.host
            .memory_put(&b.chat, put(MemoryScope::User, "Likes tea."));
    assert_eq!(code(b.m.block_on(refused)), "memory.scope");
    grant(&b, "chat", UserMemory::ReadWrite);
    let ok =
        b.m.host
            .memory_put(&b.chat, put(MemoryScope::User, "Likes tea."));
    assert!(b.m.block_on(ok).is_ok());
}

#[test]
fn an_apps_memory_is_its_own() {
    let b = bench();
    grant(&b, "chat", UserMemory::None);
    grant(&b, "docs", UserMemory::None);
    let mine =
        b.m.block_on(
            b.m.host
                .memory_put(&b.chat, put(MemoryScope::App, "Project is Atlas.")),
        )
        .unwrap()
        .memory;
    assert_eq!(mine.place, Place::app("chat", None));
    let id = mine.reference.id.clone();
    // Another app neither lists, gets, pins nor forgets it.
    let theirs =
        b.m.block_on(b.m.host.memory_list(&b.docs, MemoryQuery::default()));
    assert!(theirs.unwrap().is_empty());
    assert_eq!(
        b.m.block_on(b.m.host.memory_get(&b.docs, &id)).unwrap_err(),
        HostError::NotFound
    );
    assert_eq!(
        b.m.block_on(b.m.host.memory_forget(&b.docs, &id))
            .unwrap_err(),
        HostError::NotFound
    );
    assert_eq!(
        b.m.block_on(b.m.host.memory_pin(&b.docs, &id, true))
            .unwrap_err(),
        HostError::NotFound
    );
    // Its own app pins, revises and forgets it.
    b.m.block_on(b.m.host.memory_pin(&b.chat, &id, true))
        .unwrap();
    let mut again = put(MemoryScope::App, "Project is Atlas 2.");
    again.id = Some(id.clone());
    let revised = b.m.block_on(b.m.host.memory_put(&b.chat, again)).unwrap();
    assert_eq!(revised.op, MemoryOp::Revised);
    assert!(revised.memory.pinned);
    let kept = b.m.block_on(b.m.host.memory_get(&b.chat, &id)).unwrap();
    assert_eq!(kept.len(), 2);
    let gone = b.m.block_on(b.m.host.memory_forget(&b.chat, &id)).unwrap();
    assert_eq!(gone, revised.memory.reference);
    assert_eq!(
        b.m.block_on(b.m.host.memory_get(&b.chat, &id)).unwrap_err(),
        HostError::NotFound
    );
}

#[test]
fn the_shell_reaches_every_app_and_alone_resets_a_scope() {
    let b = bench();
    grant(&b, "chat", UserMemory::ReadWrite);
    for text in ["One.", "Two."] {
        let p = b.m.host.memory_put(&b.chat, put(MemoryScope::App, text));
        b.m.block_on(p).unwrap();
    }
    b.m.block_on(
        b.m.host
            .memory_put(&b.chat, put(MemoryScope::User, "Three.")),
    )
    .unwrap();
    let q = MemoryQuery {
        scope: Some(MemoryScope::App),
        app: Some(AppId::from("chat")),
        ..MemoryQuery::default()
    };
    let all = b.m.block_on(b.m.host.memory_list(&b.shell, q)).unwrap();
    assert_eq!(all.len(), 2);
    let found = MemoryQuery {
        text: Some("two".into()),
        ..MemoryQuery::default()
    };
    let found = b.m.block_on(b.m.host.memory_list(&b.chat, found)).unwrap();
    assert_eq!(found.len(), 1);
    let refused = b.m.host.memory_reset(&b.chat, MemoryScope::App, None, None);
    assert_eq!(b.m.block_on(refused).unwrap_err(), HostError::Unauthorized);
    let app = Some(AppId::from("chat"));
    let reset = b.m.host.memory_reset(&b.shell, MemoryScope::App, app, None);
    assert_eq!(b.m.block_on(reset).unwrap(), 2);
    assert_eq!(b.m.memory.len(), 1, "the user's memory stays");
    // The audit names what changed, never the text.
    let audit = b.m.block_on(b.m.host.activity(&b.shell, None)).unwrap();
    let memory: Vec<&AuditRecord> = audit.iter().filter(|r| r.kind == "memory").collect();
    assert_eq!(memory.len(), 5, "{audit:?}");
    for r in memory {
        assert!(
            !r.detail.contains("One") && !r.detail.contains("Three"),
            "{r:?}"
        );
    }
}

#[test]
fn a_put_never_stores_a_secret_and_flags_a_sensitive_memory() {
    let b = bench();
    let card = put(MemoryScope::User, "Card 4111 1111 1111 1111");
    let refused = b.m.block_on(b.m.host.memory_put(&b.shell, card));
    match refused {
        Err(HostError::Memory { code, message }) => {
            assert_eq!(code, "memory.never_store");
            assert!(!message.contains("4111"), "{message}");
        }
        other => panic!("{other:?}"),
    }
    let health = put(MemoryScope::User, "Has diabetes.");
    let saved = b.m.block_on(b.m.host.memory_put(&b.shell, health)).unwrap();
    assert!(saved.memory.sensitive);
    let long = put(MemoryScope::User, &"x".repeat(501));
    assert_eq!(
        code(b.m.block_on(b.m.host.memory_put(&b.shell, long))),
        "memory.invalid"
    );
}

#[test]
fn a_put_takes_the_one_write_path_of_the_tools() {
    let b = bench();
    // A character that does not show is refused, as in a model's write.
    let hidden = put(MemoryScope::User, "Likes jazz\u{200b} records.");
    let refused = b.m.block_on(b.m.host.memory_put(&b.shell, hidden));
    assert_eq!(code(refused), "memory.invalid");
    assert_eq!(b.m.memory.len(), 0);
    // One line.
    let messy = put(MemoryScope::User, "Likes\n\tjazz records.");
    let saved = b.m.block_on(b.m.host.memory_put(&b.shell, messy)).unwrap();
    assert_eq!(saved.memory.text, "Likes jazz records.");
    // The same words again write nothing and answer the kept entry.
    let again = put(MemoryScope::User, "likes  JAZZ records.");
    let kept = b.m.block_on(b.m.host.memory_put(&b.shell, again)).unwrap();
    assert_eq!(kept.memory.reference, saved.memory.reference);
    assert_eq!(b.m.memory.len(), 1);
    // A full shelf is refused, and nothing is deleted to make room.
    for n in 1..harness_memory::ENTRIES_MAX {
        let p = put(
            MemoryScope::User,
            &format!("Fact number {n} about the person."),
        );
        b.m.block_on(b.m.host.memory_put(&b.shell, p)).unwrap();
    }
    let over = put(MemoryScope::User, "One more fact than the shelf holds.");
    assert_eq!(
        code(b.m.block_on(b.m.host.memory_put(&b.shell, over))),
        "memory.full"
    );
    assert_eq!(b.m.memory.len(), harness_memory::ENTRIES_MAX);
}

#[test]
fn a_view_never_reaches_the_users_memory() {
    let b = bench();
    b.m.block_on(
        b.m.host
            .memory_put(&b.shell, put(MemoryScope::User, "Is vegetarian.")),
    )
    .unwrap();
    let v = b.m.caller(&b.m.app_token("card", AppKind::View));
    grant(&b, "card", UserMemory::ReadWrite);
    let listed =
        b.m.block_on(b.m.host.memory_list(&v, MemoryQuery::default()));
    assert!(listed.unwrap().is_empty());
    let refused =
        b.m.host
            .memory_put(&v, put(MemoryScope::User, "Likes tea."));
    assert_eq!(code(b.m.block_on(refused)), "memory.scope");
}

#[test]
fn every_change_is_audited_with_who_made_it() {
    let b = bench();
    grant(&b, "chat", UserMemory::ReadWrite);
    let id =
        b.m.block_on(
            b.m.host
                .memory_put(&b.chat, put(MemoryScope::App, "Uses Atlas.")),
        )
        .unwrap()
        .memory
        .reference
        .id;
    b.m.block_on(b.m.host.memory_pin(&b.chat, &id, true))
        .unwrap();
    b.m.block_on(b.m.host.memory_pin(&b.shell, &id, false))
        .unwrap();
    b.m.block_on(b.m.host.memory_forget(&b.shell, &id)).unwrap();
    let audit = b.m.block_on(b.m.host.activity(&b.shell, None)).unwrap();
    let details: Vec<&str> = audit
        .iter()
        .filter(|r| r.kind == "memory")
        .map(|r| r.detail.as_str())
        .collect();
    let want = [
        format!("created {id} revision 1 (app) by app chat"),
        format!("pinned {id} revision 1 (app) by app chat"),
        format!("unpinned {id} revision 1 (app) by the person in the shell"),
        format!("deleted {id} revision 1 (app) by the person in the shell"),
    ];
    assert_eq!(details, want);
}

#[test]
fn an_agents_notes_are_its_apps_and_reached_by_naming_the_agent() {
    let b = bench();
    grant(&b, "chat", UserMemory::None);
    grant(&b, "docs", UserMemory::None);
    let mut note = put(MemoryScope::Agent, "Checked the build at nine.");
    note.kind = MemoryKind::Note;
    let unnamed = b.m.host.memory_put(&b.chat, note.clone());
    assert_eq!(code(b.m.block_on(unnamed)), "memory.invalid");
    note.agent = Some(PresetId::from("helper"));
    let saved = b.m.block_on(b.m.host.memory_put(&b.chat, note)).unwrap();
    assert_eq!(saved.memory.place, Place::agent_of("chat", "helper"));
    let id = saved.memory.reference.id;
    // The app lists its agent's notes when it names the agent.
    let q = MemoryQuery {
        agent: Some(PresetId::from("helper")),
        ..MemoryQuery::default()
    };
    let listed = b.m.block_on(b.m.host.memory_list(&b.chat, q.clone()));
    assert_eq!(listed.unwrap().len(), 1);
    // Another app neither lists nor reaches them.
    let theirs = b.m.block_on(b.m.host.memory_list(&b.docs, q));
    assert!(theirs.unwrap().is_empty());
    assert_eq!(
        b.m.block_on(b.m.host.memory_get(&b.docs, &id)).unwrap_err(),
        HostError::NotFound
    );
    // Without app memory the app no longer reaches them.
    b.m.scopes.set_memory(
        &AppId::from("chat"),
        Some(MemoryGrant {
            user: UserMemory::Read,
            app: false,
        }),
    );
    assert_eq!(
        b.m.block_on(b.m.host.memory_get(&b.chat, &id)).unwrap_err(),
        HostError::NotFound
    );
    // The shell resets that agent's notes alone.
    let (app, agent) = (Some(AppId::from("chat")), Some(PresetId::from("helper")));
    let reset =
        b.m.host
            .memory_reset(&b.shell, MemoryScope::Agent, app, agent);
    assert_eq!(b.m.block_on(reset).unwrap(), 1);
    assert!(b.m.memory.is_empty());
}

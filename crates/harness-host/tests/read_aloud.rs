// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read aloud: the plan of one reply of a recorded session, and reading
//! it on the speaker, which writes nothing to its log; the voice an app
//! chose; the files `audio_transcribe` may read.

use harness_core::*;
use harness_host::*;
use harness_log::{SessionMeta, SessionStore};
use harness_senses::speech::{voice, AudioFiles, ScriptedSpeaker, Speaker};
use harness_toolkit::files::MemoryFs;
use std::sync::Arc;

/// `events` with every `session.start` naming the built-in `chat` at the
/// version the harness ships.
fn on_chat(mut events: Vec<SessionEvent>) -> Vec<SessionEvent> {
    let (_, parsed) = harness_preset::builtin("chat").expect("a built-in");
    let version = parsed.preset.expect("it parses").reference.version;
    for e in &mut events {
        if let Event::SessionStart(s) = &mut e.event {
            s.preset.version = version;
        }
    }
    events
}

fn row(events: &[SessionEvent]) -> SessionMeta {
    let start = events.iter().find_map(|e| match &e.event {
        Event::SessionStart(s) => Some(s.clone()),
        _ => None,
    });
    let start = start.expect("a session.start");
    SessionMeta {
        id: events[0].session.clone(),
        app: start.app,
        class: start.class,
        preset: start.preset,
        title: None,
        status: Status::Active,
        archived: false,
        forked_from: None,
        created_at: events[0].at,
        updated_at: events.last().map_or(0, |e| e.at),
        model: None,
        parent: None,
    }
}

/// The first session of `chat-basic`, recovered on `m`: its id, events,
/// the owner and its replies.
fn recovered(m: &MemoryHost) -> (SessionId, Vec<SessionEvent>, Caller, Vec<Seq>) {
    let all = on_chat(harness_testkit::fixtures::chat_basic().events);
    let id = all[0].session.clone();
    // The first session only; its forks are sessions of their own.
    let events: Vec<SessionEvent> = all.into_iter().filter(|e| e.session == id).collect();
    m.block_on(m.store.append(&id, &events)).unwrap();
    m.block_on(SessionStore::put_meta(&*m.store, &row(&events)))
        .unwrap();
    assert_eq!(m.block_on(m.host.recover()), Ok(1));
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let replies: Vec<Seq> = (events.iter())
        .filter(|e| e.session == id && matches!(e.event, Event::Assistant(_)))
        .map(|e| e.seq)
        .collect();
    (id, events, a, replies)
}

// T-KIT-16-4
#[test]
fn read_aloud_writes_nothing_to_the_log() {
    let m = MemoryHost::new();
    let (id, events, a, replies) = recovered(&m);
    assert!(replies.len() >= 3, "{replies:?}");
    let before = m.store.events(&id);
    let plan = m
        .block_on(m.host.read_aloud_plan(&a, &id, replies[1]))
        .unwrap();
    assert!(!plan.text.is_empty());
    assert_eq!(plan.segments.first().map(|r| r.start), Some(0));
    assert_eq!(plan.segments.last().map(|r| r.end), Some(plan.text.len()));
    assert_eq!(
        plan.estimate_ms,
        harness_core::speech_text::speech_estimate_ms(&plan.text)
    );
    let after = m.store.events(&id);
    assert_eq!(after.len(), before.len());
    assert_eq!(
        serde_json::to_string(&after).unwrap(),
        serde_json::to_string(&before).unwrap()
    );
    // A user message is not a reply.
    let user = (events.iter())
        .find(|e| matches!(e.event, Event::User(_)))
        .map(|e| e.seq)
        .unwrap();
    let not = m.block_on(m.host.read_aloud_plan(&a, &id, user));
    assert_eq!(not, Err(HostError::NotFound));
    // The owner only: the shell and another app are refused.
    let shell = m.caller(&m.shell_token());
    let other = m.caller(&m.app_token("notes", AppKind::FirstParty));
    let plan = |c: &Caller| m.block_on(m.host.read_aloud_plan(c, &id, replies[1]));
    assert_eq!(plan(&shell), Err(HostError::Unauthorized));
    assert_eq!(plan(&other), Err(HostError::NotFound));
}

fn speaking(speaker: Arc<ScriptedSpeaker>) -> MemoryHost {
    MemoryHost::builder().speaker(speaker).build()
}

/// The phases of the readings the subscription saw, until `n` of them.
fn phases(m: &MemoryHost, sub: &mut Subscription, n: usize) -> Vec<ReadPhase> {
    let mut seen = Vec::new();
    while seen.len() < n {
        if let Some(Update::Speech(u)) = m.block_on(sub.next_update()) {
            seen.push(u.phase);
        }
    }
    seen
}

// T-AUD-31-3
#[test]
fn reading_appends_nothing_to_the_log() {
    let speaker = Arc::new(ScriptedSpeaker::new(vec![voice("v1")]));
    let m = speaking(speaker.clone());
    let (id, _, a, replies) = recovered(&m);
    let before = serde_json::to_string(&m.store.events(&id)).unwrap();
    let last = m.store.events(&id).last().unwrap().seq;
    let mut sub = m.block_on(m.host.subscribe(&a, &id, last)).unwrap();
    m.block_on(m.host.read_aloud(&a, &id, replies[1])).unwrap();
    m.run();
    assert_eq!(
        phases(&m, &mut sub, 2),
        [ReadPhase::Reading, ReadPhase::Done]
    );
    let spoken = speaker.spoken();
    assert!(!spoken.is_empty());
    assert_eq!(spoken[0].utterance, format!("read-{}-0", replies[1]));
    assert_eq!(serde_json::to_string(&m.store.events(&id)).unwrap(), before);
}

#[test]
fn a_reading_stops_when_asked_and_speaks_in_the_apps_voice() {
    let speaker = Arc::new(ScriptedSpeaker::new(vec![voice("v1"), voice("v2")]).held());
    let m = speaking(speaker.clone());
    let (id, _, a, replies) = recovered(&m);
    let ids: Vec<String> = m
        .block_on(m.host.voices())
        .into_iter()
        .map(|v| v.id)
        .collect();
    assert_eq!(ids, ["v1", "v2"]);
    let unknown = m.host.set_voice(&a, Some("x9".into()), 100);
    assert!(matches!(
        m.block_on(unknown),
        Err(HostError::InvalidInput(_))
    ));
    let shell = m.caller(&m.shell_token());
    let by_shell = m.block_on(m.host.set_voice(&shell, None, 100));
    assert_eq!(by_shell, Err(HostError::Unauthorized));
    m.block_on(m.host.set_voice(&a, Some("v2".into()), 250))
        .unwrap();
    let last = m.store.events(&id).last().unwrap().seq;
    let mut sub = m.block_on(m.host.subscribe(&a, &id, last)).unwrap();
    m.block_on(m.host.read_aloud(&a, &id, replies[1])).unwrap();
    m.run();
    assert_eq!(phases(&m, &mut sub, 1), [ReadPhase::Reading]);
    assert_eq!(m.block_on(speaker.busy()), Some(id.clone()));
    m.block_on(m.host.stop_reading(&a, &id)).unwrap();
    m.run();
    assert_eq!(phases(&m, &mut sub, 1), [ReadPhase::Stopped]);
    let s = &speaker.spoken()[0];
    assert_eq!((s.voice.as_deref(), s.rate), (Some("v2"), 200));
    let other = m.caller(&m.app_token("notes", AppKind::FirstParty));
    let foreign = m.block_on(m.host.read_aloud(&other, &id, replies[1]));
    assert_eq!(foreign, Err(HostError::NotFound));
}

#[test]
fn without_a_speaker_nothing_is_read() {
    let m = MemoryHost::new();
    let (id, _, a, replies) = recovered(&m);
    let r = m.block_on(m.host.read_aloud(&a, &id, replies[1]));
    let code = harness_core::senses::errors::SENSES_UNAVAILABLE;
    assert!(matches!(r, Err(HostError::Sense(c, _)) if c == code));
    assert!(m.block_on(m.host.voices()).is_empty());
}

// T-AUD-29-3, at the files' end: a path outside the linked folders is
// refused by the files kit's rules before any listener is asked, and so
// is anything inside version-control metadata.
#[test]
fn audio_transcribe_refuses_paths_outside_grants() {
    let fs = Arc::new(MemoryFs::new());
    fs.link("chat", "work", "work", true);
    fs.put("work", "notes.wav", "RIFF");
    fs.put("work", ".git/hooks/talk.wav", "RIFF");
    let files = FolderAudio::new(fs);
    let cx = harness_tools::ToolCtx {
        session: SessionId::from("ses_a"),
        app: AppId::new("chat"),
        call: CallId::new("call_1"),
        now: 0,
        child: None,
        result_cap: None,
        turn: None,
        asker: None,
        approved: false,
    };
    let code = |path: &str| {
        let r = harness_core::contract::wait(files.resolve(&cx, path));
        r.err()
            .and_then(|d| d.error)
            .map(|e| e.code)
            .unwrap_or_default()
    };
    // The files kit names a path in no linked folder `files.not_linked`.
    assert_eq!(code("/etc/secret.wav"), "files.not_linked");
    assert_eq!(code("work/../secret.wav"), "files.outside_folder");
    assert_eq!(code("work/gone.wav"), "files.not_found");
    // Read by the files kit's rules: nothing in version-control metadata.
    assert_eq!(code("work/.git/hooks/talk.wav"), "files.protected");
    let (file, access) =
        harness_core::contract::wait(files.resolve(&cx, "work/notes.wav")).unwrap();
    assert_eq!(
        (file.name.as_str(), file.path.as_str()),
        ("notes.wav", "work/notes.wav")
    );
    assert_eq!(access.scope.kind, ScopeKind::Folder);
}

// T-AUD-14-3: nothing here fetches a speech model. With none installed,
// `audio_transcribe` answers `speech.no_model` and the listener is asked
// only for its roles: no start, no file job, and no call to download.
#[test]
fn model_download_needs_a_person() {
    use harness_senses::listener::{RoleInfo, RoleState};
    use harness_senses::speech::SpeechKit;
    use harness_senses::{ScriptedListener, SpeechRole};
    use harness_tools::{Kit, ToolOutput};
    let fs = Arc::new(MemoryFs::new());
    fs.link("chat", "work", "work", true);
    fs.put("work", "notes.wav", "RIFF");
    let absent = RoleInfo {
        installed: false,
        state: RoleState::Unprepared,
        ..RoleInfo::ready(SpeechRole::Accurate, false)
    };
    let ear = Arc::new(ScriptedListener::new(Vec::new()).with_roles(vec![absent]));
    let kit = SpeechKit::new(FolderAudio::new(fs)).listener(ear.clone());
    let (app, session) = (AppId::new("chat"), SessionId::from("ses_a"));
    let tools = kit.tools(&app, &session, &SessionClass::Interactive);
    let tool = tools.iter().find(|t| t.spec().name == "audio_transcribe");
    let cx = harness_tools::ToolCtx {
        session,
        app,
        call: CallId::new("call_1"),
        now: 0,
        child: None,
        result_cap: None,
        turn: None,
        asker: None,
        approved: true,
    };
    let input = Value::object([("path", Value::from("work/notes.wav"))]);
    let out = harness_core::contract::wait(tool.expect("offered").call(&input, &cx));
    let ToolOutput::Done(done) = out else {
        panic!("no question");
    };
    let code = done.error.map(|e| e.code);
    assert_eq!(
        code.as_deref(),
        Some(harness_core::senses::errors::SPEECH_NO_MODEL)
    );
    assert_eq!(ear.calls(), ["roles"]);
}

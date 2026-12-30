// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pictures and documents sent with a message: the limits of a message's
//! pictures, and the text of its documents filled before the turn.

mod files_bench;

use files_bench::*;
use harness_core::*;
use harness_host::*;
use harness_toolkit::files::{DocText, FsError};

/// A message with these attachments, each stored as a blob of the app.
fn message(b: &Bench, s: &SessionId, files: &[(&str, &str, u64)]) -> Input {
    let mut content = vec![Block::text("Look at these.")];
    for (name, media_type, bytes) in files {
        let put = b.m.blobs.put(&AppId::from("chat"), s, media_type, vec![0]);
        let blob = b.m.block_on(put).unwrap();
        content.push(Block::Attachment(Attachment {
            blob,
            name: (*name).into(),
            media_type: (*media_type).into(),
            bytes: *bytes,
            text: None,
            width: None,
            height: None,
        }));
    }
    Input {
        content,
        client_ref: None,
        user_action: None,
    }
}

/// The attachments the session's log holds, in order.
fn logged(b: &Bench, s: &SessionId) -> Vec<Attachment> {
    let users = b.m.log(s).into_iter().filter_map(|e| match e.event {
        Event::User(u) => Some(u.content),
        _ => None,
    });
    let blocks = users.flatten();
    blocks
        .filter_map(|b| match b {
            Block::Attachment(a) => Some(a),
            _ => None,
        })
        .collect()
}

fn doc(text: &str) -> DocText {
    DocText {
        text: text.into(),
        kind: "PDF".into(),
        units: 1,
        blank: Vec::new(),
        cut: false,
    }
}

#[test]
fn a_refused_picture_message_appends_nothing() {
    let b = bench(&[]);
    let s = b.create("supervised");
    let before = b.m.log(&s).len();
    let pictures: Vec<(String, &str, u64)> = (0..21)
        .map(|i| (format!("{i}.png"), "image/png", 1 << 20))
        .collect();
    let refs: Vec<(&str, &str, u64)> = pictures
        .iter()
        .map(|(n, m, x)| (n.as_str(), *m, *x))
        .collect();
    let input = message(&b, &s, &refs);
    let sent = b.m.block_on(b.m.host.send(&b.app, &s, input));
    let want = "attachment.too_many: at most 20 images a message";
    assert_eq!(sent.unwrap_err(), HostError::InvalidInput(want.into()));
    assert_eq!(b.m.log(&s).len(), before);
}

/// A message with one attachment said to be `said` (media type, bytes)
/// whose blob is stored as `real`.
fn misstated(b: &Bench, s: &SessionId, said: (&str, u64), real: (&str, usize)) -> Input {
    let mut input = message(b, s, &[("shot.png", said.0, said.1)]);
    let put =
        b.m.blobs
            .put(&AppId::from("chat"), s, real.0, vec![0; real.1]);
    if let Block::Attachment(a) = &mut input.content[1] {
        a.blob = b.m.block_on(put).unwrap();
    }
    input
}

// The store's size and media type count, not the sender's: a picture
// said to be 1 KB that holds 51 MB is refused, and the log holds the
// real values.
#[test]
fn attachment_sizes_are_the_stores() {
    let b = bench(&[]);
    let s = b.create("supervised");
    let big = misstated(&b, &s, ("image/png", 1024), ("image/png", 51 << 20));
    let sent = b.m.block_on(b.m.host.send(&b.app, &s, big));
    let want = "attachment.too_large: shot.png is 51 MB; the limit is 50 MB";
    assert_eq!(sent.unwrap_err(), HostError::InvalidInput(want.into()));
    let small = misstated(&b, &s, ("text/plain", 9), ("image/png", 3));
    b.send(&s, small, &[]);
    let a = logged(&b, &s).pop().unwrap();
    assert_eq!((a.bytes, a.media_type.as_str()), (3, "image/png"));
}

// T-KIT-07-1
#[test]
fn document_attachment_text_is_filled_on_send() {
    let b = bench(&[]);
    let s = b.create("supervised");
    let folder = format!("attachments:{s}");
    b.reader.script(&folder, "r.pdf", Ok(doc("Alpha Beta")));
    b.send(&s, message(&b, &s, &[("r.pdf", "application/pdf", 9)]), &[]);
    assert_eq!(logged(&b, &s)[0].text.as_deref(), Some("Alpha Beta"));
    assert_eq!(b.reader.calls(), 1);
}

// T-KIT-07-2
#[test]
fn unreadable_document_does_not_fail_send() {
    let b = bench(&[]);
    let s = b.create("supervised");
    let folder = format!("attachments:{s}");
    let locked = FsError::new("files.encrypted", "the file is protected");
    b.reader.script(&folder, "locked.pdf", Err(locked));
    let input = message(&b, &s, &[("locked.pdf", "application/pdf", 9)]);
    b.send(&s, input, &[]);
    let want = "[locked.pdf could not be read: the file is protected]";
    assert_eq!(logged(&b, &s)[0].text.as_deref(), Some(want));
}

// T-KIT-07-3: six documents of a kind the reader lists (pdf here).
#[test]
fn only_five_documents_a_message_are_extracted() {
    let b = bench(&[]);
    let s = b.create("supervised");
    let folder = format!("attachments:{s}");
    let names: Vec<String> = (1..=6).map(|i| format!("d{i}.pdf")).collect();
    for n in &names {
        b.reader.script(&folder, n, Ok(doc(n)));
    }
    let files: Vec<(&str, &str, u64)> = names
        .iter()
        .map(|n| (n.as_str(), "application/pdf", 9))
        .collect();
    b.send(&s, message(&b, &s, &files), &[]);
    assert_eq!(b.reader.calls(), 5);
    let texts: Vec<Option<String>> = logged(&b, &s).into_iter().map(|a| a.text).collect();
    let want: Vec<Option<String>> = (1..=5)
        .map(|i| Some(format!("d{i}.pdf")))
        .chain([None])
        .collect();
    assert_eq!(texts, want);
}

/// A host whose device reads pictures: Design/shot.png says two lines.
fn with_pictures() -> Bench {
    use harness_toolkit::media::{FakeImages, ImageFacts};
    let images = std::sync::Arc::new(FakeImages::new());
    let facts = ImageFacts {
        width: 800,
        height: 600,
        kind: "png".into(),
        bytes: 12_345,
    };
    images.picture("Design/shot.png", facts, &["Invoice 7", "Total 42.10"]);
    let b = bench_with(&[], None, |h, _| h.images(images));
    b.fs.put_hollow("f1", "shot.png", 12_345);
    b
}

#[test]
fn image_read_is_offered_only_with_a_picture_reader() {
    let b = bench(&[]);
    b.grant(Effect::ReadsPrivateData);
    let s = b.create("trusted");
    b.turn(&s, "Hi", &[]);
    assert!(!b.offered().iter().any(|t| t == "image_read"));
    let b = with_pictures();
    b.grant(Effect::ReadsPrivateData);
    let s = b.create("trusted");
    b.turn(&s, "Hi", &[]);
    assert!(b.offered().iter().any(|t| t == "image_read"));
}

#[test]
fn image_read_runs_with_a_read_grant() {
    let b = with_pictures();
    b.grant(Effect::ReadsPrivateData);
    let s = b.create("supervised");
    b.turn(
        &s,
        "Read it",
        &[("image_read", r#"{"path":"Design/shot.png"}"#)],
    );
    let r = b.results(&s).pop().expect("a result");
    let want = "image shot.png 800x600 png 12345 bytes\ntext:\nInvoice 7\nTotal 42.10";
    assert_eq!(text(&r), want, "{:?}", code(&r));
}

/// The artifact events of a session's log.
fn artifact_events(b: &Bench, s: &SessionId) -> Vec<ArtifactEvent> {
    let log = b.m.log(s).into_iter();
    log.filter_map(|e| match e.event {
        Event::Artifact(a) => Some(a),
        _ => None,
    })
    .collect()
}

fn with_artifacts() -> Bench {
    let store = std::sync::Arc::new(harness_toolkit::services::FakeArtifacts::default());
    bench_with(&[], None, |h, _| h.artifacts(store))
}

// T-KIT-10-2, on the host: the loop logs the store's events.
#[test]
fn artifact_versions_are_logged_with_their_calls() {
    let b = with_artifacts();
    let s = b.create("strict");
    let first = r##"{"title":"Plan","kind":"markdown","text":"# A"}"##;
    let second = r##"{"title":"Plan","kind":"markdown","text":"# B","artifact":"art_0001"}"##;
    b.turn(&s, "Write it", &[("artifact_write", first)]);
    b.turn(&s, "Change it", &[("artifact_write", second)]);
    let texts: Vec<String> = b.results(&s).iter().map(text).collect();
    let want = [
        "Saved art_0001 version 1 (3 bytes)",
        "Saved art_0001 version 2 (3 bytes)",
    ];
    assert_eq!(texts, want);
    let ops: Vec<_> = artifact_events(&b, &s)
        .iter()
        .map(|a| a.op.clone())
        .collect();
    assert_eq!(ops, [ArtifactOp::Create, ArtifactOp::Update]);
    assert!(artifact_events(&b, &s).iter().all(|a| a.call.is_some()));
}

// T-KIT-10-3, on the host: a refused version writes no event.
#[test]
fn a_refused_version_logs_no_event() {
    let b = with_artifacts();
    let s = b.create("strict");
    let first = r##"{"title":"Plan","kind":"markdown","text":"# A"}"##;
    let csv = r#"{"title":"Plan","kind":"csv","text":"a,b","artifact":"art_0001"}"#;
    b.turn(&s, "Write it", &[("artifact_write", first)]);
    b.turn(&s, "As a table", &[("artifact_write", csv)]);
    let last = b.results(&s).pop().unwrap();
    assert_eq!(code(&last), Some("documents.kind_changed"));
    assert_eq!(artifact_events(&b, &s).len(), 1);
}

#[test]
fn present_files_runs_with_a_read_grant() {
    let b = bench(&[("report.md", "# Report")]);
    b.grant(Effect::ReadsPrivateData);
    let s = b.create("supervised");
    let call = r#"{"paths":"Design/report.md","note":"Done"}"#;
    b.turn(&s, "Show me", &[("present_files", call)]);
    let r = b.results(&s).pop().unwrap();
    assert_eq!(text(&r), "Presented Design/report.md (8 bytes)");
}

// A grant on Design only: a path in another linked folder is not
// presented beside it, and its size is not told.
#[test]
fn present_files_stays_in_one_folder() {
    let b = bench(&[("report.md", "# Report")]);
    b.fs.link("chat", "f9", "Secret", false);
    b.fs.put_hollow("f9", "plan.pdf", 48_213);
    b.grant(Effect::ReadsPrivateData);
    let s = b.create("trusted");
    let call = r#"{"paths":"Design/report.md\nSecret/plan.pdf"}"#;
    b.turn(&s, "Show me", &[("present_files", call)]);
    let r = b.results(&s).pop().unwrap();
    assert_eq!(code(&r), Some("files.cross_folder"));
    let want = "Design/report.md and Secret/plan.pdf are in two linked folders; \
                nothing was presented";
    assert_eq!(text(&r), want);
    assert!(r.meta.is_none());
    // Alone, the ungranted folder is judged on its own grant: denied.
    b.turn(
        &s,
        "Show me",
        &[("present_files", r#"{"paths":"Secret/plan.pdf"}"#)],
    );
    let r = b.results(&s).pop().unwrap();
    assert!(!text(&r).contains("47 KB"), "{}", text(&r));
    assert!(r.meta.is_none());
}

fn with_converter() -> (
    Bench,
    std::sync::Arc<harness_toolkit::documents::FakeDocuments>,
) {
    use harness_toolkit::documents::FakeDocuments;
    let mut made = None;
    let b = bench_with(&[("notes.md", "# Notes\n")], None, |h, fs| {
        let fake = std::sync::Arc::new(FakeDocuments::new(fs.clone()));
        made = Some(fake.clone());
        h.documents(fake)
    });
    (b, made.expect("the converter"))
}

#[test]
fn doc_convert_writes_with_a_write_grant() {
    let (b, _) = with_converter();
    b.grant(Effect::ReadsPrivateData);
    b.grant(Effect::ModifiesData);
    let s = b.create("supervised");
    let call = r#"{"path":"Design/notes.md","to":"pdf"}"#;
    b.turn(&s, "As a pdf", &[("doc_convert", call)]);
    let r = b.results(&s).pop().unwrap();
    assert_eq!(text(&r), "Wrote Design/notes.pdf (1 KB)", "{:?}", code(&r));
    assert_eq!(b.fs.size("f1", "notes.pdf"), Some(1024));
}

#[test]
fn a_stalled_conversion_is_killed_at_its_limit() {
    let (b, fake) = with_converter();
    b.grant(Effect::ReadsPrivateData);
    b.grant(Effect::ModifiesData);
    fake.stall();
    let s = b.create("supervised");
    b.m.model
        .calls(&[("doc_convert", r#"{"path":"Design/notes.md","to":"pdf"}"#)]);
    b.m.model.text("It took too long.");
    let _ = b.m.block_on(b.m.host.send(&b.app, &s, say("As a pdf")));
    assert!(b.results(&s).is_empty());
    b.m.advance(120_000);
    assert_eq!(fake.killed().len(), 1);
    let r = b.results(&s).pop().expect("a result");
    assert_eq!(r.outcome, ToolOutcome::Timeout);
    assert!(b.fs.size("f1", "notes.pdf").is_none());
}

fn with_notifier() -> (Bench, std::sync::Arc<harness_toolkit::notify::FakeNotifier>) {
    let fake = std::sync::Arc::new(harness_toolkit::notify::FakeNotifier::new());
    let n = fake.clone();
    let b = bench_with(&[("a.md", "# A")], None, move |h, _| h.notifier(n));
    (b, fake)
}

// T-KIT-20-3, with the notice of the wait for the person's answer.
#[test]
fn long_turn_end_posts_finished() {
    let (b, fake) = with_notifier();
    b.grant(Effect::ReadsPrivateData);
    let s = b.create("strict");
    let renamed = b.m.host.rename_session(&b.app, &s, "Trip plan".into());
    b.m.block_on(renamed).unwrap();
    b.turn(&s, "Read it", &[("read_file", r#"{"path":"Design/a.md"}"#)]);
    let bodies = |f: &harness_toolkit::notify::FakeNotifier| {
        f.posts().into_iter().map(|p| p.3).collect::<Vec<_>>()
    };
    assert_eq!(bodies(&fake), ["Needs your answer: Trip plan"]);
    b.m.advance(61_000);
    b.decide(&s, true);
    b.m.advance(10);
    assert_eq!(
        bodies(&fake),
        ["Needs your answer: Trip plan", "Finished: Trip plan"]
    );
    // A short turn posts nothing more.
    b.turn(&s, "Hi", &[]);
    assert_eq!(bodies(&fake).len(), 2);
}

#[test]
fn notify_is_a_tool_only_with_a_notifier() {
    let named = |b: &Bench| {
        let s = b.create("trusted");
        b.turn(&s, "Hi", &[]);
        b.offered().iter().any(|t| t == "notify")
    };
    assert!(!named(&bench(&[])));
    assert!(named(&with_notifier().0));
}

/// The seq of the session's first event of a kind.
fn seq_of(b: &Bench, s: &SessionId, kind: &str) -> Seq {
    let log = b.m.log(s);
    log.iter()
        .find(|e| e.event.type_name() == kind)
        .expect("the event")
        .seq
}

// T-KIT-26-3
#[test]
fn feedback_needs_an_assistant_message() {
    let b = bench(&[]);
    let s = b.create("trusted");
    b.turn(&s, "Hi", &[]);
    let before = b.m.log(&s).len();
    let user = seq_of(&b, &s, "user");
    let rate =
        b.m.host
            .record_feedback(&b.app, &s, Some(user), Some(Rating::Positive), None, None);
    let Err(HostError::InvalidInput(text)) = b.m.block_on(rate) else {
        panic!("refused")
    };
    assert!(text.starts_with("feedback.not_assistant_message"), "{text}");
    assert_eq!(b.m.log(&s).len(), before);
}

#[test]
fn feedback_is_kept_and_the_latest_holds() {
    let b = bench(&[]);
    let s = b.create("trusted");
    b.turn(&s, "Hi", &[]);
    let reply = seq_of(&b, &s, "assistant");
    let host = &b.m.host;
    let blank = host.record_feedback(&b.app, &s, Some(reply), None, Some("  ".into()), None);
    let Err(HostError::InvalidInput(text)) = b.m.block_on(blank) else {
        panic!("refused")
    };
    assert!(text.starts_with("feedback.note_blank"), "{text}");
    for rating in [Rating::Positive, Rating::Negative] {
        let rate = host.record_feedback(&b.app, &s, Some(reply), Some(rating), None, None);
        assert!(b.m.block_on(rate).unwrap() > reply);
    }
    let remark = host.record_feedback(
        &b.app,
        &s,
        None,
        None,
        Some("slow today".into()),
        Some("speed".into()),
    );
    b.m.block_on(remark).unwrap();
    let now = b.m.block_on(host.list_feedback(&b.app, &s)).unwrap();
    assert_eq!(now.messages[&reply].rating, Some(Rating::Negative));
    assert_eq!(
        now.session.and_then(|f| f.category).as_deref(),
        Some("speed")
    );
    // The next request holds none of it.
    b.turn(&s, "Again", &[]);
    let reqs = b.m.model.requests.lock().unwrap();
    let last = serde_json::to_string(&reqs.last().unwrap().messages).unwrap();
    assert!(!last.contains("slow today"));
}

// KIT-26 rule 1: the owner only; the shell and another app are refused.
#[test]
fn feedback_is_the_owners_only() {
    let b = bench(&[]);
    let s = b.create("trusted");
    b.turn(&s, "Hi", &[]);
    let reply = seq_of(&b, &s, "assistant");
    let other = b.m.caller(&b.m.app_token("notes", AppKind::FirstParty));
    let before = b.m.log(&s).len();
    for (who, want) in [
        (&b.shell, HostError::Unauthorized),
        (&other, HostError::NotFound),
    ] {
        let host = &b.m.host;
        let rate = host.record_feedback(who, &s, Some(reply), Some(Rating::Positive), None, None);
        assert_eq!(b.m.block_on(rate), Err(want.clone()));
        assert_eq!(b.m.block_on(host.list_feedback(who, &s)).err(), Some(want));
    }
    assert_eq!(b.m.log(&s).len(), before);
}

#[test]
fn extracted_documents_must_fit_the_message_together() {
    let b = bench(&[]);
    let s = b.create("supervised");
    let folder = format!("attachments:{s}");
    let text = "x".repeat(4 * 1024 * 1024);
    let names = ["a.pdf", "b.pdf", "c.pdf", "d.pdf", "e.pdf"];
    for name in names {
        b.reader.script(&folder, name, Ok(doc(&text)));
    }
    let files = names.map(|n| (n, "application/pdf", 9));
    let input = message(&b, &s, &files);
    let before = b.m.log(&s);
    let sent = b.m.block_on(b.m.host.send(&b.app, &s, input));
    assert!(matches!(sent, Err(HostError::InvalidInput(t)) if t.contains("message takes")));
    assert_eq!(b.reader.calls(), 5);
    assert_eq!(b.m.log(&s), before);
    assert!(b.m.model.requests.lock().unwrap().is_empty());
}

#[test]
fn repeated_feedback_queued_during_a_step_has_no_sequence_yet() {
    let b = bench(&[]);
    let s = b.create("trusted");
    let rate = || {
        b.m.block_on(b.m.host.record_feedback(
            &b.app,
            &s,
            None,
            None,
            Some("same note".into()),
            None,
        ))
        .unwrap()
    };
    let first = rate();
    assert!(first > 0);
    assert!(rate() > first);
    b.m.model.hang(Vec::new());
    b.turn(&s, "Wait", &[]);
    b.m.run();
    assert_eq!(rate(), 0);
    let count = || {
        b.m.log(&s)
            .iter()
            .filter(|e| matches!(e.event, Event::Feedback(_)))
            .count()
    };
    assert_eq!(count(), 2);
    b.m.block_on(b.m.host.cancel(&b.app, &s)).unwrap();
    b.m.run();
    assert_eq!(count(), 3);
}

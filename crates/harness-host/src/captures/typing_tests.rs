// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where a dictation's text is typed, judged on the read it is typed at.

use super::*;
use harness_core::capture::AppRef;

fn focus(app: &str, id: &str, secure: bool) -> Focus {
    Focus {
        app: AppRef {
            id: app.into(),
            name: app.into(),
        },
        field: Some("text field".into()),
        secure,
        protected: false,
        id: id.into(),
        before: None,
        after: None,
        selection: false,
    }
}

fn code(at: Result<&Focus, (SinkError, Option<&Focus>)>) -> Option<&'static str> {
    at.err().map(|(e, _)| e.code)
}

/// The loop judged the start's read, as the stop's came after its wait;
/// the host types at the stop's read, a secure field: refused there.
#[test]
fn a_late_stop_read_is_judged_where_the_text_is_typed() {
    let reads = [
        Some(focus("com.example.editor", "f1", false)),
        Some(focus("com.example.bank", "f2", true)),
    ];
    let at = typed_at(&reads, &CaptureTarget::Stop);
    assert_eq!(code(at), Some(errors::TYPING_SECURE_FIELD));
    let (_, f) = typed_at(&reads, &CaptureTarget::Stop).unwrap_err();
    assert_eq!(f.map(|f| f.id.as_str()), Some("f2"));
    let at = typed_at(&reads, &CaptureTarget::Start).unwrap();
    assert_eq!(at.id, "f1");
}

#[test]
fn a_protected_app_or_no_read_types_nothing() {
    let mut bank = focus("com.example.bank", "f3", false);
    bank.protected = true;
    let reads = [Some(bank)];
    let at = typed_at(&reads, &CaptureTarget::Start);
    assert_eq!(code(at), Some(errors::TYPING_PROTECTED_APP));
    let at = typed_at(&[None], &CaptureTarget::Stop);
    assert_eq!(code(at), Some(errors::TYPING_NO_FIELD));
}

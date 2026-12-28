// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whether a capture may start. A capture is not a tool call: no model
//! asks for one, and no approval stands in for the person's own act. Every
//! condition of [`judge`] must hold.

use crate::{may_answer, Caller};
use harness_core::capture::{CaptureKind, CaptureSource};
use harness_core::senses::errors;
use harness_core::ScopeKind;
use harness_core::{AppId, SessionClass};

/// The longest a dictation or a spoken message may run: 20 minutes.
pub const SPEECH_MAX_MS: u64 = 20 * 60_000;
/// The longest a spoken message may run: 2 minutes.
pub const VOICE_INPUT_MAX_MS: u64 = 2 * 60_000;
/// How long a dictation may run when the preset says nothing: 5 minutes.
pub const DICTATION_DEFAULT_MS: u64 = 5 * 60_000;
/// The longest a meeting may run: 4 hours.
pub const MEETING_MAX_MS: u64 = 4 * 3_600_000;
/// The longest a screen watch may run: 12 hours.
pub const SCREEN_WATCH_MAX_MS: u64 = 12 * 3_600_000;

/// The longest a capture of this kind may run: no preset may ask more.
pub fn longest(kind: &CaptureKind) -> u64 {
    match kind {
        CaptureKind::Meeting => MEETING_MAX_MS,
        CaptureKind::ScreenWatch => SCREEN_WATCH_MAX_MS,
        CaptureKind::VoiceInput => VOICE_INPUT_MAX_MS,
        _ => SPEECH_MAX_MS,
    }
}

/// How long a capture of this kind runs when the preset names no
/// `max_ms`.
pub fn default_ms(kind: &CaptureKind) -> u64 {
    match kind {
        CaptureKind::Dictation => DICTATION_DEFAULT_MS,
        other => longest(other),
    }
}

/// A capture someone asks to start.
#[derive(Clone, Copy, Debug)]
pub struct CaptureRequest<'a> {
    /// Who asks.
    pub caller: &'a Caller,
    /// The app the session belongs to.
    pub owner: &'a AppId,
    /// The session's class.
    pub class: &'a SessionClass,
    /// The kinds its preset allows.
    pub allowed: &'a [CaptureKind],
    /// What it is for.
    pub kind: &'a CaptureKind,
    /// What it listens to.
    pub sources: &'a [CaptureSource],
    /// Its text is typed into the person's app: a dictation whose preset
    /// delivers by typing. It then needs the typing grant too.
    pub delivers: bool,
}

/// Why a capture may not start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureRefusal {
    /// No person takes part in the session.
    Class,
    /// The caller is neither the owning first-party app nor the shell.
    Caller,
    /// The preset does not allow the kind, or the kind and the sources do
    /// not go together.
    Preset,
    /// A permission is missing: this scope.
    NotGranted(ScopeKind, &'static str),
    /// Another capture listens.
    Busy,
    /// No verified user-action token for exactly this.
    NoToken,
}

impl CaptureRefusal {
    /// Its code (`harness_core::senses::errors`); `None` for a missing
    /// user action, which has its own error.
    pub fn code(&self) -> Option<&'static str> {
        Some(match self {
            CaptureRefusal::Class => errors::CAPTURE_CLASS,
            CaptureRefusal::Caller => errors::CAPTURE_CALLER,
            CaptureRefusal::Preset => errors::CAPTURE_PRESET,
            CaptureRefusal::NotGranted(..) => errors::CAPTURE_NOT_GRANTED,
            CaptureRefusal::Busy => errors::CAPTURE_BUSY,
            CaptureRefusal::NoToken => return None,
        })
    }

    /// What happened, for a person.
    pub fn message(&self) -> &'static str {
        match self {
            CaptureRefusal::Class => "Only a session a person takes part in may record.",
            CaptureRefusal::Caller => "This app may not record in this session.",
            CaptureRefusal::Preset => "This kind of recording is not set up for this session.",
            CaptureRefusal::NotGranted(ScopeKind::Typing, _) => {
                "The app has no permission to type into other apps."
            }
            CaptureRefusal::NotGranted(ScopeKind::Screen, _) => {
                "The app has no permission to read the screen."
            }
            CaptureRefusal::NotGranted(_, "system") => {
                "The app has no permission to record the computer's sound."
            }
            CaptureRefusal::NotGranted(..) => "The app has no permission to use the microphone.",
            CaptureRefusal::Busy => "Another recording is running.",
            CaptureRefusal::NoToken => "A person has to start a recording.",
        }
    }
}

/// The permissions a capture needs, as scope kinds and ids: read for each
/// source, and write for typing when its text is typed (`delivers`).
pub fn needs(
    sources: &[CaptureSource],
    delivers: bool,
) -> impl Iterator<Item = (ScopeKind, &'static str)> {
    let typing = delivers.then_some((ScopeKind::Typing, "cursor"));
    let heard: Vec<_> = sources.iter().filter_map(source_scope).collect();
    heard.into_iter().chain(typing)
}

/// The scope of one source: the microphone, the computer's sound, or the
/// screen's apps; `None` for anything else.
pub fn source_scope(source: &CaptureSource) -> Option<(ScopeKind, &'static str)> {
    match source {
        CaptureSource::Mic => Some((ScopeKind::Audio, "mic")),
        CaptureSource::System => Some((ScopeKind::Audio, "system")),
        CaptureSource::Screen => Some((ScopeKind::Screen, "apps")),
        _ => None,
    }
}

/// The kind may listen to these: the microphone alone for a dictation or a
/// spoken message; the computer's sound, alone or with the microphone, for
/// a meeting; the screen alone for a screen watch.
fn go_together(kind: &CaptureKind, sources: &[CaptureSource]) -> bool {
    use CaptureSource::{Mic, System};
    match kind {
        CaptureKind::Dictation | CaptureKind::VoiceInput => sources == [Mic],
        CaptureKind::Meeting => {
            sources == [System] || sources == [Mic, System] || sources == [System, Mic]
        }
        CaptureKind::ScreenWatch => sources == [CaptureSource::Screen],
        _ => false,
    }
}

/// Whether the capture may start. `granted` answers for one permission,
/// `busy` whether another capture listens. `person` checks, and spends,
/// the user-action token: it is asked last, and only when everything else
/// holds.
pub fn judge(
    r: &CaptureRequest<'_>,
    granted: impl Fn(&ScopeKind, &str) -> bool,
    busy: bool,
    person: impl FnOnce() -> bool,
) -> Result<(), CaptureRefusal> {
    if *r.class != SessionClass::Interactive {
        return Err(CaptureRefusal::Class);
    }
    if may_answer(r.caller, r.owner).is_err() {
        return Err(CaptureRefusal::Caller);
    }
    if !r.allowed.contains(r.kind) || !go_together(r.kind, r.sources) {
        return Err(CaptureRefusal::Preset);
    }
    for (kind, id) in needs(r.sources, r.delivers) {
        if !granted(&kind, id) {
            return Err(CaptureRefusal::NotGranted(kind, id));
        }
    }
    if busy {
        return Err(CaptureRefusal::Busy);
    }
    if !person() {
        return Err(CaptureRefusal::NoToken);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AppKind;
    use std::cell::Cell;

    struct Case {
        class: SessionClass,
        caller: Caller,
        kind: CaptureKind,
        sources: Vec<CaptureSource>,
        denied: Option<&'static str>,
        busy: bool,
        person: bool,
    }

    fn fine() -> Case {
        Case {
            class: SessionClass::Interactive,
            caller: Caller::first_party("voice"),
            kind: CaptureKind::Dictation,
            sources: vec![CaptureSource::Mic],
            denied: None,
            busy: false,
            person: true,
        }
    }

    /// The verdict, and whether the token was asked for.
    fn run(c: &Case) -> (Result<(), CaptureRefusal>, bool) {
        let asked = Cell::new(false);
        let r = CaptureRequest {
            caller: &c.caller,
            owner: &AppId::from("voice"),
            class: &c.class,
            allowed: &[CaptureKind::Dictation, CaptureKind::Meeting],
            kind: &c.kind,
            sources: &c.sources,
            delivers: c.kind == CaptureKind::Dictation,
        };
        let verdict = judge(
            &r,
            |_, id| Some(id) != c.denied,
            c.busy,
            || {
                asked.set(true);
                c.person
            },
        );
        (verdict, asked.get())
    }

    #[test]
    fn a_capture_starts_only_when_every_condition_holds() {
        use CaptureRefusal::{Busy, Class, NoToken, NotGranted, Preset};
        assert_eq!(run(&fine()), (Ok(()), true));
        let shell = Case {
            caller: Caller::Shell,
            ..fine()
        };
        assert_eq!(run(&shell), (Ok(()), true));
        let app = |app: &str, kind| Caller::App {
            app: AppId::from(app),
            kind,
        };
        let refused = [
            (
                Class,
                Case {
                    class: SessionClass::Autonomous,
                    ..fine()
                },
            ),
            (
                CaptureRefusal::Caller,
                Case {
                    caller: app("other", AppKind::FirstParty),
                    ..fine()
                },
            ),
            (
                CaptureRefusal::Caller,
                Case {
                    caller: app("voice", AppKind::View),
                    ..fine()
                },
            ),
            (
                CaptureRefusal::Caller,
                Case {
                    caller: app("voice", AppKind::ThirdParty),
                    ..fine()
                },
            ),
            (
                Preset,
                Case {
                    kind: CaptureKind::VoiceInput,
                    ..fine()
                },
            ),
            (
                Preset,
                Case {
                    kind: CaptureKind::ScreenWatch,
                    ..fine()
                },
            ),
            (
                Preset,
                Case {
                    sources: vec![],
                    ..fine()
                },
            ),
            (
                Preset,
                Case {
                    sources: vec![CaptureSource::System],
                    ..fine()
                },
            ),
            (
                Preset,
                Case {
                    sources: vec![CaptureSource::Mic; 2],
                    ..fine()
                },
            ),
            (
                NotGranted(ScopeKind::Audio, "mic"),
                Case {
                    denied: Some("mic"),
                    ..fine()
                },
            ),
            (
                NotGranted(ScopeKind::Typing, "cursor"),
                Case {
                    denied: Some("cursor"),
                    ..fine()
                },
            ),
            (
                Busy,
                Case {
                    busy: true,
                    ..fine()
                },
            ),
        ];
        for (why, case) in refused {
            assert_eq!(run(&case), (Err(why), false));
        }
        let nobody = Case {
            person: false,
            ..fine()
        };
        assert_eq!(run(&nobody), (Err(NoToken), true));
    }

    #[test]
    fn a_meeting_needs_no_permission_to_type() {
        let meeting = Case {
            kind: CaptureKind::Meeting,
            sources: vec![CaptureSource::Mic, CaptureSource::System],
            denied: Some("cursor"),
            ..fine()
        };
        assert_eq!(run(&meeting).0, Ok(()));
        let deaf = Case {
            denied: Some("system"),
            ..meeting
        };
        let why = CaptureRefusal::NotGranted(ScopeKind::Audio, "system");
        assert_eq!(run(&deaf).0, Err(why));
        assert_eq!(longest(&CaptureKind::Meeting), MEETING_MAX_MS);
        assert_eq!(longest(&CaptureKind::Dictation), 1_200_000);
    }
}

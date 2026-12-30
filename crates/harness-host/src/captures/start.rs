// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The steps of a start that ask the listener (rule AUD-01.2 to 3): what
//! the computer allows now, the speech model's role, and what the listener
//! is asked to open.

use harness_core::capture::{CaptureKind, CaptureSource};
use harness_core::senses::errors;
use harness_core::SessionId;
use harness_loop::{CaptureSpec, Opened};
use harness_preset::CaptureSettings;
use harness_senses::audio::{echo_default, resolve_echo};
use harness_senses::listener::{
    choose_role, default_order, may_start, ChosenRole, ListenInfo, ListenerStatus, Need,
    Permission, RoleInfo, SystemScope,
};
use harness_senses::transcript::Source;
use harness_senses::{ListenSpec, SenseError, SenseResult, SpeechRole};

/// The computer lets the capture hear what it asks: the system's sound
/// can be read, and the microphone is not refused.
pub(super) fn allowed(spec: &CaptureSpec, status: &ListenerStatus) -> SenseResult<()> {
    let system = spec.sources.contains(&CaptureSource::System);
    if system && status.system_audio.is_none() {
        let why = "This computer cannot record its own sound.";
        return Err(SenseError::new(errors::SENSES_UNSUPPORTED, why));
    }
    if spec.sources.contains(&CaptureSource::Mic) && status.microphone == Permission::Denied {
        let why = "Isonomic is not allowed to use the microphone yet.";
        return Err(SenseError::new(errors::SENSES_NOT_PERMITTED, why));
    }
    let screen_path = status.system_audio == Some(harness_core::capture::SystemPath::Screen);
    if system && screen_path && status.system_permission == Permission::Denied {
        let why = "Isonomic is not allowed to record the screen's sound yet (Screen Recording).";
        return Err(SenseError::new(errors::SENSES_NOT_PERMITTED, why));
    }
    Ok(())
}

/// The role the capture runs with: the one asked for, or the preset's
/// order, among those the machine has; it must be able to start.
pub(super) fn role(
    spec: &CaptureSpec,
    order: &[String],
    roles: &[RoleInfo],
) -> SenseResult<ChosenRole> {
    let need = Need::of(&spec.kind);
    let order: Vec<SpeechRole> = match spec.role {
        Some(role) if !roles.iter().any(|r| r.role == role) => {
            let none = "No speech model is installed for this.";
            return Err(SenseError::new(errors::SPEECH_NO_MODEL, none));
        }
        Some(role) => vec![role],
        None if order.is_empty() => default_order(need).to_vec(),
        None => order.iter().filter_map(|r| SpeechRole::named(r)).collect(),
    };
    let chosen = choose_role(spec.language.as_deref(), need, &order, roles)?;
    let state = roles
        .iter()
        .find(|r| r.role == chosen.role)
        .map(|r| &r.state);
    if let Some(Err(code)) = state.map(may_start) {
        let why = match code {
            errors::SPEECH_MEMORY => "There is not enough memory for a speech model.",
            _ => "The speech model is not ready.",
        };
        return Err(SenseError::new(code, why));
    }
    Ok(chosen)
}

fn heard_from(source: &CaptureSource) -> Option<Source> {
    match source {
        CaptureSource::Mic => Some(Source::Mic),
        CaptureSource::System => Some(Source::System),
        _ => None,
    }
}

/// What the listener is asked to open, and what the log says it opened.
/// The capture's id is filled in once `capture.start` names it.
pub(super) fn listen_spec(
    session: &SessionId,
    spec: &CaptureSpec,
    (chosen, partials): (ChosenRole, bool),
    settings: &CaptureSettings,
    status: &ListenerStatus,
) -> (ListenSpec, Opened) {
    let meeting = spec.kind == CaptureKind::Meeting;
    let echo = echo_default(settings.echo_cancel.as_ref(), &spec.kind);
    let call = status.call_app.as_ref().filter(|_| meeting);
    let scope = match call {
        Some(app) => SystemScope::App(app.id.clone()),
        None => SystemScope::All,
    };
    let system = spec.sources.contains(&CaptureSource::System);
    let mic = spec.sources.contains(&CaptureSource::Mic);
    let info = ListenInfo {
        mic_mode: mic.then(|| resolve_echo(&echo, &spec.sources, status.route)),
        system_scope: system.then(|| call.map_or("all".into(), |a| a.id.clone())),
        system_path: status.system_audio.clone().filter(|_| system),
        ..ListenInfo::default()
    };
    let listen = ListenSpec {
        session: session.clone(),
        capture: harness_core::CaptureId::from(""),
        sources: spec.sources.iter().filter_map(heard_from).collect(),
        role: chosen.role,
        language: spec.language.clone(),
        vocabulary: spec.vocabulary.clone(),
        partials,
        echo_cancel: echo,
        kind: spec.kind.clone(),
        device: None,
        start_percent: settings.vad_start,
        end_percent: settings.vad_end,
        tail_ms: if meeting { (0, 0) } else { (200, 600) },
        scope,
    };
    let opened = Opened {
        info,
        slow: chosen.slow,
        vocabulary_cut: false,
    };
    (listen, opened)
}

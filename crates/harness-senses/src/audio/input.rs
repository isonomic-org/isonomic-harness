// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which microphone to open, and how (rules AUD-03, AUD-05).

use crate::listener::{InputDevice, Route, Transport};
use crate::{SenseError, SenseResult};
use harness_core::capture::{CaptureKind, CaptureSource, EchoCancel, MicMode};
use harness_core::senses::errors;

/// The device to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChosenInput {
    /// Its id.
    pub id: String,
    /// The pinned device was missing; this is the default.
    pub fallback: bool,
}

/// The device for a capture: the pinned one when present, else the
/// default; a meeting avoids a wireless default for a wired one when asked.
pub fn choose_input(
    inputs: &[InputDevice],
    pinned: Option<&str>,
    avoid_bluetooth: bool,
    kind: &CaptureKind,
) -> SenseResult<ChosenInput> {
    let default = inputs.iter().find(|d| d.default).or(inputs.first());
    let default = default
        .ok_or_else(|| SenseError::new(errors::AUDIO_NO_INPUT, "No microphone is connected."))?;
    let chosen = |d: &InputDevice, fallback| {
        Ok(ChosenInput {
            id: d.id.clone(),
            fallback,
        })
    };
    if let Some(pin) = pinned {
        return match inputs.iter().find(|d| d.id == pin) {
            Some(d) => chosen(d, false),
            None => chosen(default, true),
        };
    }
    let wireless = default.transport == Transport::Bluetooth;
    if avoid_bluetooth && wireless && *kind == CaptureKind::Meeting {
        let by = |t: Transport| inputs.iter().find(|d| d.transport == t);
        if let Some(d) = by(Transport::BuiltIn).or(by(Transport::Usb)) {
            return chosen(d, false);
        }
    }
    chosen(default, false)
}

/// The spec's echo option made concrete: given, or `auto` for a meeting
/// and `off` otherwise.
pub fn echo_default(asked: Option<&EchoCancel>, kind: &CaptureKind) -> EchoCancel {
    match (asked, kind) {
        (Some(e), _) => e.clone(),
        (None, CaptureKind::Meeting) => EchoCancel::Auto,
        (None, _) => EchoCancel::Off,
    }
}

/// How the microphone is opened: voice processing on `on`, and on `auto`
/// only beside the computer's sound coming out of speakers. Voice
/// processing lowers every other app's sound, so headphones open it plain.
pub fn resolve_echo(echo: &EchoCancel, sources: &[CaptureSource], route: Route) -> MicMode {
    let both = sources.contains(&CaptureSource::Mic) && sources.contains(&CaptureSource::System);
    match echo {
        EchoCancel::On => MicMode::Voice,
        EchoCancel::Auto if both && route != Route::Headphones => MicMode::Voice,
        _ => MicMode::Raw,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(id: &str, transport: Transport, default: bool) -> InputDevice {
        InputDevice {
            id: id.into(),
            name: id.into(),
            transport,
            default,
        }
    }

    // T-AUD-03-1
    #[test]
    fn choose_input_prefers_wired_over_bluetooth_default() {
        let all = [
            dev("bt", Transport::Bluetooth, true),
            dev("usb", Transport::Usb, false),
            dev("mac", Transport::BuiltIn, false),
        ];
        let meeting = CaptureKind::Meeting;
        assert_eq!(choose_input(&all, None, true, &meeting).unwrap().id, "mac");
        assert_eq!(
            choose_input(&all[..2], None, true, &meeting).unwrap().id,
            "usb"
        );
        assert_eq!(choose_input(&all, None, false, &meeting).unwrap().id, "bt");
        assert_eq!(
            choose_input(&all, None, true, &CaptureKind::Dictation)
                .unwrap()
                .id,
            "bt"
        );
        let none = choose_input(&[], None, true, &meeting).unwrap_err();
        assert_eq!(none.code, errors::AUDIO_NO_INPUT);
    }

    // T-AUD-03-2
    #[test]
    fn choose_input_falls_back_when_pinned_missing() {
        let all = [
            dev("mac", Transport::BuiltIn, true),
            dev("usb", Transport::Usb, false),
        ];
        let kind = CaptureKind::Meeting;
        let pinned = choose_input(&all, Some("usb"), true, &kind).unwrap();
        assert_eq!(
            pinned,
            ChosenInput {
                id: "usb".into(),
                fallback: false
            }
        );
        let gone = choose_input(&all, Some("old"), true, &kind).unwrap();
        assert_eq!(
            gone,
            ChosenInput {
                id: "mac".into(),
                fallback: true
            }
        );
    }

    // T-AUD-05-1
    #[test]
    fn resolve_echo_auto_follows_route() {
        let both = [CaptureSource::Mic, CaptureSource::System];
        assert_eq!(
            resolve_echo(&EchoCancel::Auto, &both, Route::Speakers),
            MicMode::Voice
        );
        assert_eq!(
            resolve_echo(&EchoCancel::Auto, &both, Route::Unknown),
            MicMode::Voice
        );
        assert_eq!(
            resolve_echo(&EchoCancel::Auto, &both, Route::Headphones),
            MicMode::Raw
        );
        assert_eq!(
            resolve_echo(&EchoCancel::On, &both, Route::Headphones),
            MicMode::Voice
        );
        assert_eq!(
            resolve_echo(&EchoCancel::Off, &both, Route::Speakers),
            MicMode::Raw
        );
        assert_eq!(echo_default(None, &CaptureKind::Meeting), EchoCancel::Auto);
        assert_eq!(echo_default(None, &CaptureKind::Dictation), EchoCancel::Off);
    }

    // T-AUD-05-2
    #[test]
    fn resolve_echo_is_raw_without_system_source() {
        let mic = [CaptureSource::Mic];
        assert_eq!(
            resolve_echo(&EchoCancel::Auto, &mic, Route::Speakers),
            MicMode::Raw
        );
        assert_eq!(
            resolve_echo(&EchoCancel::Auto, &mic, Route::Unknown),
            MicMode::Raw
        );
    }
}

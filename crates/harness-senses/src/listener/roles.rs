// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which speech role serves a capture (rules AUD-13 to AUD-16): by
//! language, place, memory and speed; whether it may start; how much sound
//! may wait; and how long a decode may take. Speeds are real-time factors
//! in thousandths (`150` is 0.15).

use super::{FailReason, RoleInfo, RoleState, SpeechRole};
use crate::{SenseError, SenseResult};
use harness_core::capture::CaptureKind;
use harness_core::senses::errors;
use std::collections::VecDeque;

/// What a role is needed for; it picks the speed gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// Dictation and voice input: 150.
    Dictation,
    /// A meeting: 350.
    Meeting,
    /// A file: 500.
    File,
}

impl Need {
    /// The gate, in thousandths.
    pub fn gate(self) -> u16 {
        match self {
            Need::Dictation => 150,
            Need::Meeting => 350,
            Need::File => 500,
        }
    }

    /// The need of a capture kind.
    pub fn of(kind: &CaptureKind) -> Need {
        match kind {
            CaptureKind::Meeting => Need::Meeting,
            _ => Need::Dictation,
        }
    }
}

/// The role to use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChosenRole {
    /// The role.
    pub role: SpeechRole,
    /// No role passed the gate; this one is the least slow.
    pub slow: bool,
}

/// The order of roles when the preset names none.
pub fn default_order(need: Need) -> [SpeechRole; 3] {
    use SpeechRole::*;
    match need {
        Need::Dictation => [Fast, Accurate, Wide],
        _ => [Accurate, Fast, Wide],
    }
}

fn serves(r: &RoleInfo, language: Option<&str>) -> bool {
    let Some(tag) = language else {
        return r.installed;
    };
    let primary = tag.split('-').next().unwrap_or(tag);
    r.installed
        && r.languages
            .iter()
            .any(|l| l == "*" || l == tag || l == primary)
}

/// The role for a capture or a file: one that serves the language, runs
/// here, has the memory, and is fast enough, in `order`; else the least
/// slow.
pub fn choose_role(
    language: Option<&str>,
    need: Need,
    order: &[SpeechRole],
    roles: &[RoleInfo],
) -> SenseResult<ChosenRole> {
    let serving: Vec<&RoleInfo> = roles.iter().filter(|r| serves(r, language)).collect();
    if serving.is_empty() {
        let why = match language {
            Some(tag) => format!("No speech model for {tag} is installed."),
            None => "No speech model is installed.".into(),
        };
        return Err(SenseError::new(errors::SPEECH_NO_MODEL, why));
    }
    let local: Vec<&RoleInfo> = serving.into_iter().filter(|r| r.local).collect();
    if local.is_empty() {
        let why = "Speech is only transcribed on this computer.";
        return Err(SenseError::new(errors::SENSES_UNSUPPORTED, why));
    }
    let fits: Vec<&RoleInfo> = local
        .into_iter()
        .filter(|r| r.state != RoleState::Failed(FailReason::Memory))
        .collect();
    if fits.is_empty() {
        let why = "There is not enough memory for a speech model.";
        return Err(SenseError::new(errors::SPEECH_MEMORY, why));
    }
    let walk = order
        .iter()
        .chain(&[SpeechRole::Fast, SpeechRole::Accurate, SpeechRole::Wide]);
    for role in walk {
        let found = fits.iter().find(|r| r.role == *role);
        if let Some(r) = found.filter(|r| r.rtf.is_none_or(|v| v <= need.gate())) {
            return Ok(ChosenRole {
                role: r.role,
                slow: false,
            });
        }
    }
    let least = fits
        .iter()
        .min_by_key(|r| r.rtf.unwrap_or(u16::MAX))
        .expect("a role");
    Ok(ChosenRole {
        role: least.role,
        slow: true,
    })
}

/// Whether a role in this state may start: ready or on standby. The code a
/// start fails with otherwise.
pub fn may_start(state: &RoleState) -> Result<(), &'static str> {
    match state {
        RoleState::Ready | RoleState::Standby => Ok(()),
        RoleState::Failed(FailReason::Memory) => Err(errors::SPEECH_MEMORY),
        _ => Err(errors::SPEECH_NO_MODEL),
    }
}

/// Whether partial text is asked of the listener: the preset and the
/// profile allow it, and the role can give it here.
pub fn partials_allowed(wanted: bool, offer_partials: bool, role: &RoleInfo) -> bool {
    wanted && offer_partials && role.partials
}

/// The running real-time factor of one role: its last 50 segments.
#[derive(Clone, Debug, Default)]
pub struct RtfMeter {
    ring: VecDeque<(u32, u32)>,
}

impl RtfMeter {
    /// An empty meter.
    pub fn new() -> Self {
        Self::default()
    }

    /// One segment's length and the time it took.
    pub fn push(&mut self, audio_ms: u32, work_ms: u32) {
        if self.ring.len() == 50 {
            self.ring.pop_front();
        }
        self.ring.push_back((audio_ms, work_ms));
    }

    /// Work over sound, in thousandths, rounded; `None` when empty.
    pub fn rtf(&self) -> Option<u16> {
        let audio: u64 = self.ring.iter().map(|p| u64::from(p.0)).sum();
        let work: u64 = self.ring.iter().map(|p| u64::from(p.1)).sum();
        (audio > 0).then(|| ((1_000 * work + audio / 2) / audio).min(u64::from(u16::MAX)) as u16)
    }
}

/// The most sound one source may have waiting.
pub const BACKLOG_MS: u64 = 120_000;

/// A segment pushed out of the queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Skipped {
    /// Where it starts.
    pub at_ms: u64,
    /// How long.
    pub ms: u64,
}

/// One source's queue of closed segments, by their times only.
#[derive(Clone, Debug, Default)]
pub struct Backlog {
    queue: VecDeque<(u64, u64)>,
    queued: u64,
}

impl Backlog {
    /// An empty queue.
    pub fn new() -> Self {
        Self::default()
    }

    /// Queue a segment; the oldest ones that no longer fit leave.
    pub fn push(&mut self, at_ms: u64, ms: u64) -> Vec<Skipped> {
        let mut out = Vec::new();
        while !self.queue.is_empty() && self.queued + ms > BACKLOG_MS {
            let (at_ms, ms) = self.queue.pop_front().expect("not empty");
            self.queued -= ms;
            out.push(Skipped { at_ms, ms });
        }
        self.queue.push_back((at_ms, ms));
        self.queued += ms;
        out
    }

    /// The oldest waiting segment leaves for the recogniser.
    pub fn pop(&mut self) -> Option<(u64, u64)> {
        let next = self.queue.pop_front()?;
        self.queued -= next.1;
        Some(next)
    }

    /// The sound waiting.
    pub fn queued_ms(&self) -> u64 {
        self.queued
    }
}

/// How long a segment's decode may take: `4 * len_ms + 10_000`.
pub fn decode_deadline_ms(len_ms: u64) -> u64 {
    4 * len_ms + 10_000
}

/// How long a file job may take: `4_000 * audio_s + 30_000`.
pub fn file_deadline_ms(audio_s: u32) -> u64 {
    4_000 * u64::from(audio_s) + 30_000
}

#[cfg(test)]
mod tests {
    use super::*;
    use SpeechRole::*;

    fn role(r: SpeechRole, rtf: Option<u16>) -> RoleInfo {
        RoleInfo {
            rtf,
            ..RoleInfo::ready(r, false)
        }
    }

    // T-AUD-13-1
    #[test]
    fn choose_role_takes_first_in_order_that_passes_the_gate() {
        let roles = [
            role(Fast, Some(80)),
            role(Accurate, Some(300)),
            role(Wide, None),
        ];
        let pick =
            |need, order: &[SpeechRole]| choose_role(Some("en"), need, order, &roles).unwrap();
        assert_eq!(
            pick(Need::Meeting, &default_order(Need::Meeting)),
            ChosenRole {
                role: Accurate,
                slow: false
            }
        );
        assert_eq!(
            pick(Need::Dictation, &default_order(Need::Dictation)).role,
            Fast
        );
        assert_eq!(pick(Need::Dictation, &[Accurate]).role, Fast);
        assert_eq!(pick(Need::Meeting, &[Wide]).role, Wide);
    }

    // T-AUD-13-2
    #[test]
    fn choose_role_marks_slow_when_none_passes() {
        let roles = [role(Fast, Some(600)), role(Accurate, Some(900))];
        let got = choose_role(None, Need::Meeting, &[Accurate], &roles).unwrap();
        assert_eq!(
            got,
            ChosenRole {
                role: Fast,
                slow: true
            }
        );
    }

    // T-AUD-13-3
    #[test]
    fn choose_role_reports_no_model() {
        let pt = RoleInfo {
            languages: vec!["pt".into()],
            ..role(Fast, None)
        };
        let code = |r: &[RoleInfo], l| choose_role(l, Need::Meeting, &[], r).unwrap_err().code;
        assert_eq!(
            code(std::slice::from_ref(&pt), Some("en-US")),
            errors::SPEECH_NO_MODEL
        );
        assert!(choose_role(Some("pt-BR"), Need::Meeting, &[], std::slice::from_ref(&pt)).is_ok());
        let gone = RoleInfo {
            installed: false,
            ..role(Fast, None)
        };
        assert_eq!(code(&[gone], None), errors::SPEECH_NO_MODEL);
        let remote = RoleInfo {
            local: false,
            ..role(Fast, None)
        };
        assert_eq!(code(&[remote], None), errors::SENSES_UNSUPPORTED);
        let full = RoleInfo {
            state: RoleState::Failed(FailReason::Memory),
            ..role(Fast, None)
        };
        assert_eq!(code(&[full], None), errors::SPEECH_MEMORY);
    }

    // T-AUD-13-4
    #[test]
    fn running_rtf_is_mean_of_last_fifty_segments() {
        let mut m = RtfMeter::new();
        assert_eq!(m.rtf(), None);
        for _ in 0..50 {
            m.push(1_000, 900);
        }
        for _ in 0..50 {
            m.push(2_000, 400);
        }
        assert_eq!(m.rtf(), Some(200));
        m.push(1_000, 1_000);
        // 49 of 2,000 ms in 400 ms and one of 1,000 in 1,000: 20,600 / 99,000.
        assert_eq!(m.rtf(), Some(208));
    }

    // T-AUD-14-1
    #[test]
    fn may_start_only_when_ready_or_standby() {
        assert_eq!(may_start(&RoleState::Ready), Ok(()));
        assert_eq!(may_start(&RoleState::Standby), Ok(()));
        let downloading = RoleState::Downloading {
            done_bytes: 1,
            total_bytes: None,
        };
        for s in [
            RoleState::Unprepared,
            downloading,
            RoleState::Checking,
            RoleState::Loading,
            RoleState::Failed(FailReason::Network),
        ] {
            assert_eq!(may_start(&s), Err(errors::SPEECH_NO_MODEL), "{s:?}");
        }
        assert_eq!(
            may_start(&RoleState::Failed(FailReason::Memory)),
            Err(errors::SPEECH_MEMORY)
        );
    }

    // T-AUD-16-1
    #[test]
    fn backlog_drops_oldest_beyond_120_seconds() {
        let mut b = Backlog::new();
        for i in 0..12 {
            assert!(b.push(i * 10_000, 10_000).is_empty());
        }
        assert_eq!(b.queued_ms(), 120_000);
        assert_eq!(
            b.push(120_000, 15_000),
            [
                Skipped {
                    at_ms: 0,
                    ms: 10_000
                },
                Skipped {
                    at_ms: 10_000,
                    ms: 10_000
                }
            ]
        );
        assert_eq!(b.queued_ms(), 115_000);
        assert_eq!(b.pop(), Some((20_000, 10_000)));
    }

    // T-AUD-16-4
    #[test]
    fn decode_deadline_is_four_times_length_plus_ten_seconds() {
        assert_eq!(decode_deadline_ms(15_000), 70_000);
        assert_eq!(decode_deadline_ms(0), 10_000);
        assert_eq!(file_deadline_ms(300), 1_230_000);
    }
}

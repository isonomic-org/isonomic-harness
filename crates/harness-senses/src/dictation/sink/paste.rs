// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! How long a paste waits for the target to read the clipboard, and
//! whether it gives the clipboard back (rule 7.16.5).

/// A paste in flight. Times are milliseconds on one clock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasteState {
    /// When the transcript was published to the clipboard.
    pub published_at: u64,
    /// When the paste chord was posted; `None`: it could not be posted.
    pub injected_at: Option<u64>,
    /// When the published entry was read, each time.
    pub receipts: Vec<u64>,
    /// The clipboard was changed by someone else since publishing.
    pub taken: bool,
    /// The clipboard can publish lazily and report reads.
    pub lazy: bool,
}

/// What the paste should do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasteStep {
    /// Keep waiting.
    Wait,
    /// Stop. `read`: a counted read was seen. `restore`: give the
    /// clipboard back.
    Finish {
        /// A read after the chord was seen.
        read: bool,
        /// Give the clipboard back.
        restore: bool,
    },
}

/// A read counts once the target read after the chord went.
const QUIET_MS: u64 = 200;
/// No chord: give the clipboard back after this.
const NO_CHORD_MS: u64 = 500;
/// The longest a paste waits.
const LONGEST_MS: u64 = 3_000;
/// Without read reports, the wait after the chord.
const BLIND_MS: u64 = 500;

/// Rule 7.16.5: the first that applies.
pub fn paste_wait(state: &PasteState, now: u64) -> PasteStep {
    let counted = state
        .injected_at
        .and_then(|at| state.receipts.iter().filter(|&&r| r > at).max().copied());
    if state.taken {
        return PasteStep::Finish {
            read: counted.is_some(),
            restore: false,
        };
    }
    if let Some(last) = counted {
        if now.saturating_sub(last) >= QUIET_MS {
            return PasteStep::Finish {
                read: true,
                restore: true,
            };
        }
    }
    let since = now.saturating_sub(state.published_at);
    if state.injected_at.is_none() && since >= NO_CHORD_MS {
        return PasteStep::Finish {
            read: false,
            restore: true,
        };
    }
    if since >= LONGEST_MS {
        return PasteStep::Finish {
            read: false,
            restore: false,
        };
    }
    match state.injected_at {
        Some(at) if !state.lazy && now >= at + BLIND_MS => PasteStep::Finish {
            read: false,
            restore: true,
        },
        _ => PasteStep::Wait,
    }
}

#[cfg(test)]
#[path = "paste_tests.rs"]
mod tests;

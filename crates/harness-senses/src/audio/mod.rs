// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The rules an engine runs on sound, as pure functions over headers,
//! counts and probabilities: the harness never receives a sample. Frames
//! and their gaps, the input level, which device and mode to open, what a
//! tap on other apps covers, dropouts, and where speech starts and ends.

mod frames;
mod health;
mod input;
mod level;
pub mod segment;
mod tap;

pub use frames::{to_i16, FrameHeader, Tracker, FRAME_MS, FRAME_SAMPLES};
pub use health::Dropouts;
pub use input::{choose_input, echo_default, resolve_echo, ChosenInput};
pub use level::Meter;
pub use segment::{cut_at_limit, plan_cuts, Cut, SegCounters, Segmenter, Stretch, VAD_FRAME_MS};
pub use tap::{system_path, tap_plan, Proc, TapPlan, TapScope};

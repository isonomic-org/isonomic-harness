// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The never-store detectors, as this crate has always named them. They
//! live in `harness_memory::never_store`, beside the plan's classes, so
//! the memory crate and the policy run one set.

pub use harness_memory::never_store::detect::{
    check, explicit_request, Category, KeywordClassifier, Refused, Sensitive, SensitiveClassifier,
    CODE,
};
pub use harness_memory::never_store::{Checked, Class};

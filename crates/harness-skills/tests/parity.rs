// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Parity vectors ported from the references, one folder per reference.

#[path = "parity/R16/validator.rs"]
mod r16_validator;

#[path = "parity/R16/parser.rs"]
mod r16_parser;

#[path = "parity/R1/parser.rs"]
mod r1_parser;

#[path = "parity/R1/render.rs"]
mod r1_render;

#[path = "parity/R1/selection.rs"]
mod r1_selection;

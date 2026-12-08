// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the host checks in the names an app gives it: titles and model
//! names.

use crate::types::HostError;
use harness_core::{ErrorInfo, Title};

/// A title the person gave, as the host records it: refused when it is
/// too long or holds a control character. A title is in every page of a
/// session list.
pub(crate) fn titled(title: String) -> Result<String, HostError> {
    let most = Title::MAX_BYTES;
    if title.len() > most || title.chars().any(char::is_control) {
        let why = format!("A title is plain text of at most {most} bytes.");
        return Err(HostError::InvalidInput(why));
    }
    Ok(title)
}

/// The longest model name the host records, in bytes.
const MAX_MODEL_NAME: usize = 200;

/// A picked model's name as the host records it: trimmed; `None` when
/// blank; refused when it is too long or holds a control character.
pub(crate) fn picked(name: Option<&str>) -> Result<Option<String>, HostError> {
    let model = harness_loop::picked_model(name);
    match &model {
        Some(m) if m.len() > MAX_MODEL_NAME || m.chars().any(char::is_control) => {
            Err(HostError::Model(ErrorInfo::new(
                "model.name",
                "The model name is too long or not plain text.",
            )))
        }
        _ => Ok(model),
    }
}

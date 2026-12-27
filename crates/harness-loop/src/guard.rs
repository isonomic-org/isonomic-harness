// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the loop guards around a call (`docs/permissions.md`): the text a
//! denial gives the model, and the size of what an approval may show.

use harness_core::safe::one_line;
use harness_core::ApprovalRequest;

/// The most an approval may show, in bytes: labels, values and summary.
pub(crate) const PREVIEW_MAX: usize = 65_536;
/// The longest reason the model reads, in characters.
pub(crate) const REASON_MAX: usize = 500;

/// The result text of a call the person denied, with their reason.
pub(crate) fn denied_text(reason: Option<&str>) -> String {
    let reason = reason
        .map(|r| one_line(r, REASON_MAX))
        .filter(|r| !r.is_empty());
    match reason {
        Some(r) => format!("The person denied this action: {r}"),
        None => "The person denied this action.".to_owned(),
    }
}

/// What an approval shows, in bytes.
pub(crate) fn preview_bytes(request: &ApprovalRequest) -> usize {
    let items = request
        .preview
        .iter()
        .map(|p| p.label.len() + p.value.len());
    items.sum::<usize>() + request.summary.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    // T-PRM-07-3
    #[test]
    fn denial_reason_is_one_line_of_500_characters() {
        let mut reason = "a".repeat(10);
        reason.push('\n');
        reason.push_str(&"a".repeat(790));
        let text = denied_text(Some(&reason));
        let (_, after) = text.split_once(": ").unwrap();
        assert_eq!(after.chars().count(), 500);
        assert!(!after.contains('\n'));
        assert_eq!(denied_text(None), "The person denied this action.");
        assert_eq!(denied_text(Some(" \n ")), "The person denied this action.");
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whether a JSON file still parses after a change, and where it stops.

/// `None` when `text` parses as JSON; else the 1-based line and column of
/// the parser's error (the column counts bytes).
pub fn json_error(text: &str) -> Option<(usize, usize)> {
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(_) => None,
        Err(e) => Some((e.line().max(1), e.column().max(1))),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_trailing_comma_is_found() {
        assert_eq!(super::json_error("{\"a\": 1}\n"), None);
        assert_eq!(super::json_error("{\"a\": 1,}\n"), Some((1, 9)));
    }
}

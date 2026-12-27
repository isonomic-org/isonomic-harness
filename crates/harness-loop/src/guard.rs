// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the loop guards around a call (`docs/permissions.md`): the text a
//! denial gives the model, and the size of what an approval may show.

use harness_core::access::PreviewItem;
use harness_core::safe::one_line;
use harness_core::{injection, secrets, ApprovalRequest, ApprovalRule, Block, Effect, Value};
use harness_tools::ToolDone;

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

/// Withhold the secrets of a result that took in outside content
/// (`harness_core::secrets`); the person's own files are left as they
/// are. Returns how many were withheld; above 0, meta gains
/// `secrets_withheld`.
pub(crate) fn withhold(tool: &str, effects: &[Effect], done: &mut ToolDone) -> u32 {
    if !effects.contains(&Effect::IngestsUntrustedContent) || secrets::KEEP.contains(&tool) {
        return 0;
    }
    let mut count = 0;
    for b in &mut done.content {
        count += match b {
            Block::Text { text } => redact_text(text),
            Block::Json { value } => redact_value(value),
            _ => 0,
        };
    }
    if count > 0 {
        let n = Value::from(i64::from(count));
        match &mut done.meta {
            Some(Value::Object(map)) => {
                map.insert("secrets_withheld".to_owned(), n);
            }
            meta => *meta = Some(Value::object([("secrets_withheld", n)])),
        }
    }
    count
}

/// Withhold the secrets of one text in place; how many.
fn redact_text(text: &mut String) -> u32 {
    let (clean, n) = secrets::redact(text);
    if n > 0 {
        *text = clean;
    }
    n
}

/// Withhold the secrets of every string in a JSON value, at any depth,
/// and the whole string of a field whose name says it is secret
/// ([`secrets::assigned_secret`]); keys are left as they are.
fn redact_value(value: &mut Value) -> u32 {
    match value {
        Value::String(text) => redact_text(text),
        Value::Array(items) => items.iter_mut().map(redact_value).sum(),
        Value::Object(map) => map
            .iter_mut()
            .map(|(name, v)| match v {
                Value::String(text) if secrets::assigned_secret(name, text) => {
                    *text = secrets::WITHHELD.to_owned();
                    1
                }
                v => redact_value(v),
            })
            .sum(),
        _ => 0,
    }
}

/// Note in meta the patterns of a result that took in outside content and
/// reads like instructions. True when it does; the text is not changed.
pub(crate) fn scan(effects: &[Effect], done: &mut ToolDone) -> bool {
    if !effects.contains(&Effect::IngestsUntrustedContent) {
        return false;
    }
    let text: Vec<&str> = done
        .content
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let ids = injection::scan(&text.join("\n"));
    if ids.is_empty() {
        return false;
    }
    let list = Value::Array(ids.into_iter().map(Value::from).collect());
    match &mut done.meta {
        Some(Value::Object(map)) => {
            map.insert("injection".to_owned(), list);
        }
        meta => *meta = Some(Value::object([("injection", list)])),
    }
    true
}

/// Keep `tool` among the session's findings: each once, at most
/// [`injection::FINDINGS_MAX`].
pub(crate) fn found(findings: &mut Vec<String>, tool: &str) {
    if !findings.iter().any(|t| t == tool) && findings.len() < injection::FINDINGS_MAX {
        findings.push(tool.to_owned());
    }
}

/// The warning an outward approval gains once the session holds a
/// finding.
pub(crate) fn finding_warning(rule: &ApprovalRule, findings: &[String]) -> Option<PreviewItem> {
    let outward = matches!(rule, ApprovalRule::ThreeFlag | ApprovalRule::ActsOutward);
    (outward && !findings.is_empty()).then(|| PreviewItem::warning(&injection::warning(findings)))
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

    #[test]
    fn secrets_in_json_results_are_withheld_at_any_depth() {
        let key = format!("ghp_{}", "a".repeat(24));
        let value = Value::object([
            ("note", Value::from(format!("token {key} here"))),
            (
                "items",
                Value::Array(vec![Value::object([("k", Value::from(key.clone()))])]),
            ),
            ("count", Value::from(3_i64)),
        ]);
        let mut done = ToolDone::ok(format!("see {key}"));
        done.content.push(Block::Json { value });
        let effects = [Effect::IngestsUntrustedContent];
        assert_eq!(withhold("read_url", &effects, &mut done), 3);
        let all = serde_json::to_string(&done.content).unwrap();
        assert!(!all.contains(&key), "{all}");
        assert_eq!(all.matches(secrets::WITHHELD).count(), 3, "{all}");
        let meta = done.meta.unwrap();
        assert_eq!(meta.get("secrets_withheld"), Some(&Value::from(3_i64)));
    }

    #[test]
    fn json_fields_named_as_secrets_are_withheld_whole() {
        let value = Value::object([
            ("password", Value::from("hunter22 is long")),
            ("api_key", Value::from("plain-value-123")),
            ("Token", Value::from("abcdefgh")),
            ("token_path", Value::from("~/.config/x")),
            ("secret", Value::from("short")),
            ("title", Value::from("plain-value-123")),
        ]);
        let mut done = ToolDone::ok("");
        done.content.push(Block::Json { value });
        let effects = [Effect::IngestsUntrustedContent];
        assert_eq!(withhold("read_url", &effects, &mut done), 3);
        let Block::Json { value } = &done.content[1] else {
            panic!("json block");
        };
        let field = |k: &str| value.get(k).and_then(Value::as_str).unwrap().to_owned();
        for k in ["password", "api_key", "Token"] {
            assert_eq!(field(k), secrets::WITHHELD, "{k}");
        }
        assert_eq!(field("token_path"), "~/.config/x");
        assert_eq!(field("secret"), "short");
        assert_eq!(field("title"), "plain-value-123");
    }
}

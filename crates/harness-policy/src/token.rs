// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The rules of user-action tokens that do not depend on where tokens are
//! kept: how long each is good, and the digest that binds an approval's
//! token to what the card showed. A token for an approval decides that
//! approval only as it was shown: the same tool, input, scope and rule.

use harness_core::{ApprovalRequest, ApprovalRule, Value};

/// How long a token for an approval (or an answer) is good, from minting.
pub const APPROVAL_TOKEN_MS: u64 = 120_000;
/// How long a token for a capture is good: the person asked for it now.
pub const CAPTURE_TOKEN_MS: u64 = 10_000;
/// How long a token for a rewind is good.
pub const REWIND_TOKEN_MS: u64 = 120_000;
/// How long a token for typing into a process is good: the person pressed
/// Enter now.
pub const PROCESS_INPUT_TOKEN_MS: u64 = 10_000;
/// How long a token for taking over or showing a browser page is good:
/// the person pressed the button now.
pub const BROWSER_TOKEN_MS: u64 = 10_000;
/// How long a token for replacing the person's refused sites is good.
pub const WEB_DENY_TOKEN_MS: u64 = 120_000;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// The rule's wire name (as the schema writes it).
fn rule_name(rule: &ApprovalRule) -> &str {
    match rule {
        ApprovalRule::ActsOutward => "acts_outward",
        ApprovalRule::ExecutesCode => "executes_code",
        ApprovalRule::ThreeFlag => "three_flag",
        ApprovalRule::Autonomy => "autonomy",
        ApprovalRule::Grant => "grant",
        ApprovalRule::Sensitive => "sensitive",
        ApprovalRule::Other(name) => name,
    }
}

/// The digest of what an approval showed: FNV-1a (64 bit) over the tool's
/// name, a zero byte, the input as JSON, a zero byte, the scope's id (or
/// nothing), a zero byte and the rule's wire name; 16 lower-case hex
/// digits.
pub fn approval_digest(request: &ApprovalRequest, tool: &str, input: &Value) -> String {
    let scope = request.scope.as_ref().map(|s| s.id.as_str()).unwrap_or("");
    let rule = rule_name(&request.rule);
    let input = input.to_json();
    let mut h = FNV_OFFSET;
    let parts: [&[u8]; 7] = [
        tool.as_bytes(),
        &[0],
        input.as_bytes(),
        &[0],
        scope.as_bytes(),
        &[0],
        rule.as_bytes(),
    ];
    for b in parts.iter().flat_map(|p| p.iter()) {
        h ^= u64::from(*b);
        h = h.wrapping_mul(FNV_PRIME);
    }
    format!("{h:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use harness_core::*;

    fn request(rule: ApprovalRule, scope: Option<&str>) -> ApprovalRequest {
        ApprovalRequest {
            approval: ApprovalId::from("apv_1"),
            call: Some(CallId::from("call_1")),
            summary: "run_command".into(),
            rule,
            effects: vec![Effect::ExecutesCode],
            expires_at: None,
            scope: scope.map(|id| harness_core::access::Scope {
                kind: ScopeKind::Folder,
                id: id.into(),
                label: id.into(),
            }),
            preview: Vec::new(),
            reversible: None,
            remember: None,
            confirm: None,
            calls: Vec::new(),
        }
    }

    #[test]
    fn rules_are_named_as_the_schema_writes_them() {
        let rules = [
            ApprovalRule::ActsOutward,
            ApprovalRule::ExecutesCode,
            ApprovalRule::ThreeFlag,
            ApprovalRule::Autonomy,
            ApprovalRule::Grant,
            ApprovalRule::Other("later".into()),
        ];
        for r in rules {
            let wire = serde_json::to_string(&r).unwrap();
            assert_eq!(wire, format!("\"{}\"", rule_name(&r)));
        }
    }

    #[test]
    fn the_digest_follows_what_was_shown() {
        let cmd = |c: &str| Value::object([("command", Value::from(c))]);
        let r = request(ApprovalRule::ExecutesCode, Some("f1"));
        let d = approval_digest(&r, "run_command", &cmd("ls"));
        assert_eq!(d.len(), 16);
        assert!(d
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        assert_eq!(d, approval_digest(&r, "run_command", &cmd("ls")));
        let others = [
            approval_digest(&r, "run_command", &cmd("rm -r .")),
            approval_digest(&r, "run_code", &cmd("ls")),
            approval_digest(
                &request(ApprovalRule::ExecutesCode, Some("f2")),
                "run_command",
                &cmd("ls"),
            ),
            approval_digest(
                &request(ApprovalRule::ExecutesCode, None),
                "run_command",
                &cmd("ls"),
            ),
            approval_digest(
                &request(ApprovalRule::ThreeFlag, Some("f1")),
                "run_command",
                &cmd("ls"),
            ),
        ];
        for o in others {
            assert_ne!(o, d);
        }
        // FNV-1a of nothing but the three separators and the rule.
        let bare = approval_digest(&request(ApprovalRule::Grant, None), "", &Value::Null);
        assert_eq!(bare.len(), 16);
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The audit trail of permissions: which records Activity gets, and what
//! their details say.
//!
//! A detail is built from wire names, tool names and counts only. It never
//! copies a preview, a deny pattern, a command, a path, a person's reason
//! or any tool input: the trail says what happened, not what was in it.

use crate::exec::lock;
use crate::host::Inner;
use crate::types::AuditRecord;
use harness_core::policy_codes::{POLICY_DENIED, POLICY_UNREADABLE};
use harness_core::shell::errors::FORBIDDEN;
use harness_core::value::Value;
use harness_core::*;
use harness_toolkit::shell::floor::Floor;

/// Every kind an audit record of permissions may have.
pub const AUDIT_KINDS: &[&str] = &[
    "approval.request",
    "approval.decision",
    "grant.remember",
    "grant.revoked",
    "policy.denied",
    "shell.forbidden",
    "sandbox.refused",
    "secrets.withheld",
    "capture.start",
    "capture.end",
    "session.rewind",
    "tool.result.late",
];

/// The code of a result refused because its grant was revoked at run.
const GRANT_REVOKED: &str = "grant.revoked";

/// An enum's wire name: its variant in snake case, or the newer
/// revision's own word.
pub(crate) fn wire<T: std::fmt::Debug>(v: &T) -> String {
    let debug = format!("{v:?}");
    if let Some(word) = debug
        .strip_prefix("Other(\"")
        .and_then(|w| w.strip_suffix("\")"))
    {
        return word.to_owned();
    }
    let mut out = String::new();
    for (i, c) in debug.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// `approval.request`: "{tool} asked under {rule}".
pub(crate) fn request_detail(tool: &str, rule: &ApprovalRule) -> String {
    format!("{tool} asked under {}", wire(rule))
}

/// The tool an approval was asked for: the one its call was made to, or
/// the summary's first word when it has no call on record.
pub(crate) fn tool_named(tool: Option<String>, summary: &str) -> String {
    tool.unwrap_or_else(|| summary.split(' ').next().unwrap_or_default().to_owned())
}

/// `approval.decision`: "{decision} by {decider}, {basis}", and how long it
/// is kept when it is kept past the call.
pub(crate) fn decision_detail(d: &ApprovalDecision) -> String {
    let mut s = format!(
        "{} by {}, {}",
        wire(&d.decision),
        wire(&d.by.scope),
        wire(&d.basis)
    );
    if let Some(r) = d.remember.as_ref().filter(|r| r.rank() > 0) {
        s.push_str(&format!(", kept {}", wire(r)));
    }
    s
}

/// `grant.remember`: "{effect} on {scope kind}, {session or always}".
pub(crate) fn remember_detail(effect: &Effect, kind: &ScopeKind, how: &Remember) -> String {
    format!("{} on {}, {}", wire(effect), wire(kind), wire(how))
}

impl Inner {
    /// A person's answer was kept past its call: `grant.remember`, with
    /// the seq of the decision that kept it.
    pub(crate) fn audit_remember(
        &self,
        session: &SessionId,
        owner: &AppId,
        request: &ApprovalRequest,
        effect: &Effect,
        how: &Remember,
    ) {
        let Some(scope) = &request.scope else {
            return;
        };
        let slot = lock(&self.state).sessions.get(session).cloned();
        let seq = slot.map_or(0, |s| {
            let lp = lock(&s.lp);
            lp.events()
                .iter()
                .rev()
                .find_map(|e| match &e.event {
                    Event::ApprovalDecision(d) if d.approval == request.approval => Some(e.seq),
                    _ => None,
                })
                .unwrap_or(0)
        });
        let record = AuditRecord {
            session: session.clone(),
            app: owner.clone(),
            seq,
            at: self.now(),
            kind: "grant.remember".into(),
            call: request.call.clone(),
            detail: remember_detail(effect, &scope.kind, how),
        };
        lock(&self.state).audit.push(record);
    }
}

/// The permission records a flushed result adds, after its own
/// `tool.result` record: `(kind, detail)` pairs.
pub(crate) fn for_result(tool: &str, r: &ToolResult) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    if let Some(e) = &r.error {
        match e.code.as_str() {
            POLICY_DENIED => out.push(("policy.denied", format!("{tool} by rule"))),
            POLICY_UNREADABLE => out.push(("policy.denied", format!("{tool} unreadable"))),
            GRANT_REVOKED => out.push(("grant.revoked", tool.to_owned())),
            FORBIDDEN => {
                let name = Floor::of_refusal(&e.message).map_or("unknown", Floor::name);
                out.push(("shell.forbidden", name.to_owned()));
            }
            _ => {}
        }
    }
    let meta = r.meta.as_ref();
    if let Some(refused) = meta.and_then(|m| m.get("refused")) {
        let n = meta
            .and_then(|m| count(m.get("refused_count")))
            .or(match refused {
                Value::Array(a) => Some(a.len() as u64),
                _ => None,
            })
            .unwrap_or(0);
        out.push(("sandbox.refused", format!("{n} refused")));
    }
    if let Some(n) = meta.and_then(|m| count(m.get("secrets_withheld"))) {
        out.push(("secrets.withheld", format!("{n} withheld")));
    }
    out
}

/// A count in a result's meta.
fn count(v: Option<&Value>) -> Option<u64> {
    match v? {
        Value::Number(harness_core::value::Number::Unsigned(n)) => Some(*n),
        Value::Number(harness_core::value::Number::Signed(n)) => u64::try_from(*n).ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn details_use_wire_names() {
        assert_eq!(
            request_detail("run_command", &ApprovalRule::ExecutesCode),
            "run_command asked under executes_code"
        );
        assert_eq!(
            remember_detail(
                &Effect::ModifiesData,
                &ScopeKind::Folder,
                &Remember::Session
            ),
            "modifies_data on folder, session"
        );
    }

    #[test]
    fn a_newer_word_is_kept() {
        assert_eq!(wire(&Basis::Other("later".into())), "later");
        assert_eq!(wire(&DeciderScope::Shell), "shell");
    }

    #[test]
    fn a_floor_is_named_from_its_refusal() {
        for f in Floor::ALL {
            assert_eq!(Floor::of_refusal(&f.refusal()), Some(f));
        }
        let r = ToolResult {
            call: CallId::from("c1"),
            outcome: ToolOutcome::Error,
            content: Vec::new(),
            error: Some(ErrorInfo::new(FORBIDDEN, Floor::ForkBomb.refusal())),
            truncated: None,
            duration_ms: None,
            display: None,
            meta: None,
        };
        assert_eq!(
            for_result("run_command", &r),
            vec![("shell.forbidden", "fork_bomb".to_owned())]
        );
    }
}

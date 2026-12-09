// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! An app's preset against the host's ceiling, through `put_preset`:
//! pre-approving an outward tool (`policy.allow_outward`) is refused,
//! like a looser limit or autonomy level, unless the ceiling is
//! `trusted`. A refused preset is listed with its diagnostics and opens
//! no session. The built-in presets validate and pre-approve nothing.

use harness_core::*;
use harness_host::*;
use harness_policy::Autonomy;
use harness_preset::builtins;

fn preset(policy: &str) -> String {
    format!(
        "id = \"poster\"\nversion = 1\n[persona]\nprompt = \"You help.\"\n[tools]\nallow = [\"now\", \"send_email\"]\n[limits]\ntokens = 1000\nsteps = 4\nwall_ms = 1000\n[policy]\n{policy}\n"
    )
}

const PRE: &str = "autonomy = \"supervised\"\nallow_outward = [\"send_email\"]";

fn host(ceiling: Autonomy) -> (MemoryHost, Caller) {
    let mut cfg = memory_config();
    cfg.ceiling.autonomy = ceiling;
    let m = MemoryHost::with(cfg);
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    (m, a)
}

fn open(m: &MemoryHost, a: &Caller) -> Result<SessionId, HostError> {
    m.block_on(
        m.host
            .create_session(a, &PresetId::from("poster"), CreateOptions::default()),
    )
}

#[test]
fn pre_approval_is_refused_below_a_trusted_ceiling() {
    for ceiling in [Autonomy::Strict, Autonomy::Supervised] {
        let (m, a) = host(ceiling);
        let Err(HostError::InvalidPreset(d)) = m.block_on(m.host.put_preset(&a, preset(PRE)))
        else {
            panic!("pre-approval passed a ceiling of {ceiling:?}")
        };
        let paths: Vec<&str> = d.iter().map(|d| d.path.as_str()).collect();
        let want: &[&str] = if ceiling == Autonomy::Strict {
            &["policy.autonomy", "policy.allow_outward"]
        } else {
            &["policy.allow_outward"]
        };
        assert_eq!(paths, want);
        let listed = m.block_on(m.host.list_presets(&a)).unwrap();
        let mine = listed
            .iter()
            .find(|p| p.reference.id.as_str() == "poster")
            .unwrap();
        assert!(mine
            .diagnostics
            .iter()
            .any(|d| d.path == "policy.allow_outward"));
        assert!(open(&m, &a).is_err());
    }
}

#[test]
fn pre_approval_passes_a_trusted_ceiling_and_none_passes_any() {
    let (m, a) = host(Autonomy::Trusted);
    m.block_on(m.host.put_preset(&a, preset(PRE))).unwrap();
    open(&m, &a).unwrap();
    let (m, a) = host(Autonomy::Supervised);
    let plain = preset("autonomy = \"supervised\"");
    m.block_on(m.host.put_preset(&a, plain)).unwrap();
    open(&m, &a).unwrap();
}

#[test]
fn built_in_presets_validate_and_pre_approve_nothing() {
    for (_, parsed) in builtins() {
        assert!(!parsed.has_errors(), "{:?}", parsed.diagnostics);
        let p = parsed.preset.unwrap();
        assert!(p.policy.policy.allow_outward.is_empty());
    }
}

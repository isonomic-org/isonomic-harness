// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the host keeps from the model and the log: secrets in results
//! that took in outside content.

mod policy_bench;

use harness_core::*;
use harness_host::*;
use harness_toolkit::shell::{ScriptedExec, Step};
use policy_bench::*;

const PLANTED: &str = "planted-7f3a";

/// Every byte the session wrote and every request the model was sent.
fn everything(m: &MemoryHost, s: &SessionId) -> String {
    let log: Vec<String> = m
        .log(s)
        .iter()
        .map(|e| serde_json::to_string(e).unwrap())
        .collect();
    let sent = format!("{:?}", m.model.requests.lock().unwrap());
    format!("{}\n{sent}", log.join("\n"))
}

// T-PRM-21-3
#[test]
fn a_secret_in_a_commands_output_never_reaches_the_model_or_the_log() {
    let (m, exec, a, s) = shell(ScriptedExec::host());
    let output = format!("HOME=/home/person\nAPI_TOKEN={PLANTED}-0123456789\n");
    exec.on("cat .env", Step::Exit { code: 0, output });
    run(&m, &a, &s, "cat .env");
    decide(&m, &s, DecisionInput::Allow, None);
    let r = results(&m, &s);
    assert_eq!(r[0].outcome, ToolOutcome::Ok);
    assert!(text(&r[0]).contains("API_TOKEN=[secret withheld]"));
    assert!(text(&r[0]).contains("HOME=/home/person"));
    let meta = r[0].meta.as_ref().unwrap();
    assert_eq!(meta.get("secrets_withheld"), Some(&Value::from(1i64)));
    assert!(!everything(&m, &s).contains(PLANTED));
}

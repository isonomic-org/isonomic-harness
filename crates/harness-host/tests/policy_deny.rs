// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Deny rules, the grant again at run, and the command floor, through the
//! host: each refuses before anything is asked.

mod policy_bench;

use harness_core::access::DenyRule;
use harness_core::*;
use harness_host::*;
use policy_bench::*;

// T-PRM-05-2
#[test]
fn deny_rule_beats_session_approval() {
    let (m, fs, a, s) = files(true);
    m.model
        .calls(&[("write_file", "{\"path\":\"Design/a.txt\",\"text\":\"x\"}")]);
    send(&m, &a, &s, "Write.");
    decide(&m, &s, DecisionInput::Allow, Some(Remember::Session));
    assert_eq!(fs.get("f1", "a.txt").as_deref(), Some("x"));
    let rule = DenyRule::new("write_file", "Design/secret/*");
    m.grants.deny(&AppId::from("chat"), rule).unwrap();
    m.model.calls(&[(
        "write_file",
        "{\"path\":\"Design/secret/a.txt\",\"text\":\"y\"}",
    )]);
    send(&m, &a, &s, "Write the secret.");
    let r = results(&m, &s);
    let last = r.last().unwrap();
    assert_eq!(last.outcome, ToolOutcome::Denied);
    assert_eq!(code(last), Some("policy.denied"));
    assert_eq!(text(last), "A rule forbids this: Design/secret/*");
    assert_eq!(requests(&m, &s).len(), 1, "no approval for the denied call");
    assert_eq!(fs.get("f1", "secret/a.txt"), None);
}

#[test]
fn a_tool_a_rule_forbids_outright_is_not_offered() {
    let (m, _fs, a, _) = files(false);
    m.grants
        .deny(&AppId::from("chat"), DenyRule::new("trash_path", "*"))
        .unwrap();
    let s = create(&m, &a, "test");
    m.model
        .calls(&[("read_file", "{\"path\":\"Design/notes.md\"}")]);
    send(&m, &a, &s, "Read.");
    let offered: Vec<String> = m.model.requests.lock().unwrap()[0]
        .tools
        .iter()
        .map(|t| t.name.clone())
        .collect();
    assert!(offered.contains(&"read_file".to_string()));
    assert!(!offered.contains(&"trash_path".to_string()), "{offered:?}");
}

// T-PRM-04-3
#[test]
fn revoked_grant_refuses_at_run() {
    let (m, fs, a, s) = files(true);
    m.model
        .calls(&[("write_file", "{\"path\":\"Design/a.txt\",\"text\":\"x\"}")]);
    send(&m, &a, &s, "Write.");
    m.grants.revoke(&AppId::from("chat"), &design());
    decide(&m, &s, DecisionInput::Allow, None);
    let r = results(&m, &s);
    assert_eq!(r[0].outcome, ToolOutcome::Error);
    assert_eq!(code(&r[0]), Some("grant.revoked"));
    assert_eq!(fs.get("f1", "a.txt"), None);
}

// T-PRM-16-3
#[test]
fn a_floored_command_never_runs_at_any_autonomy_level() {
    use harness_toolkit::shell::ScriptedExec;
    let (m, exec, a, s) = shell(ScriptedExec::host());
    let trusted = SHELL_PRESET
        .replace("id = \"coder\"", "id = \"free\"")
        .replace("\"supervised\"", "\"strict\"");
    m.block_on(m.host.put_preset(&a, trusted)).unwrap();
    let free = create(&m, &a, "free");
    for s in [&s, &free] {
        run(&m, &a, s, "sudo rm -rf /");
        let r = results(&m, s);
        assert_eq!(code(&r[0]), Some("shell.forbidden"));
        assert!(requests(&m, s).is_empty());
    }
    assert!(exec.ran().is_empty());
}

#[test]
fn a_deny_rule_on_commands_refuses_each_simple_command_it_names() {
    use harness_toolkit::shell::ScriptedExec;
    let (m, exec, a, s) = shell(ScriptedExec::host());
    let rule = DenyRule::new("run_command", "git push*");
    m.grants.deny(&AppId::from("chat"), rule).unwrap();
    let commands = [
        "git push origin main",
        "make && sudo git push",
        "/usr/bin/git push origin",
    ];
    for (n, command) in commands.iter().enumerate() {
        run(&m, &a, &s, command);
        let r = results(&m, &s);
        assert_eq!(code(&r[n]), Some("policy.denied"), "{command}");
        assert_eq!(text(&r[n]), "A rule forbids this: git push*");
    }
    assert!(requests(&m, &s).is_empty(), "nothing asked");
    run(&m, &a, &s, "git status");
    assert_eq!(results(&m, &s).len(), 3, "git status is not refused");
    assert_eq!(requests(&m, &s).len(), 1, "it asks as any command does");
    assert!(exec.ran().is_empty());
}

#[test]
fn a_command_that_cannot_be_read_whole_is_refused_under_a_rule() {
    use harness_toolkit::shell::ScriptedExec;
    let (m, exec, a, s) = shell(ScriptedExec::host());
    let rule = DenyRule::new("run_command", "git push*");
    m.grants.deny(&AppId::from("chat"), rule).unwrap();
    run(&m, &a, &s, "echo 'never closed");
    let r = results(&m, &s);
    assert_eq!(code(&r[0]), Some("policy.unreadable"));
    assert!(requests(&m, &s).is_empty());
    assert!(exec.ran().is_empty());
}

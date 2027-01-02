// Copyright 2027 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A personal skill is outside text on first use and after recovery.

use super::*;
use harness_skills::{MemorySkills, Root};

#[test]
fn skill_source_controls_the_policy_flag_on_send_and_reopen() {
    let skills = Arc::new(MemorySkills::new());
    for (name, root) in [("bundled-note", Root::Bundled), ("mine", Root::Personal)] {
        let text = format!("---\nname: {name}\ndescription: Take a note.\n---\nMake a list.\n");
        skills.put(root, None, name, &text);
    }
    skills.approve("mine");
    let m = MemoryHost::with_services(memory_config(), None, Some(skills));
    let app = m.caller(&m.app_token("chat", AppKind::FirstParty));
    m.block_on(m.host.put_preset(
        &app,
        SKILLED.replace("\"bundled\"", "\"bundled\", \"personal\""),
    ))
    .unwrap();
    for (name, outside) in [("bundled-note", false), ("mine", true)] {
        let id = m
            .block_on(m.host.create_session(
                &app,
                &PresetId::from("helper"),
                CreateOptions::default(),
            ))
            .unwrap();
        let flags = || lock(&m.host.0.slot(&id).unwrap().lp).flags();
        assert!(!flags().untrusted);
        let input = Input {
            content: vec![Block::text("Notes please.")],
            ..Input::default()
        };
        let options = SendOptions::skills(vec![name.into()]);
        m.block_on(m.host.send_with(&app, &id, input, options))
            .unwrap();
        assert_eq!(flags().untrusted, outside);
        lock(&m.host.0.state).sessions.remove(&id).unwrap();
        m.host.0.skills().unwrap().forget(std::slice::from_ref(&id));
        m.block_on(m.host.open_session(&app, &id)).unwrap();
        assert_eq!(flags().untrusted, outside);
    }
}

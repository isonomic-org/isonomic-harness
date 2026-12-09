// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `skill_save` is offered only to a session whose app may save skills
//! (`ScopeResolver::may_save_skills`), whatever its preset says; a
//! resolver that does not answer lets every app, as before.

use harness_core::*;
use harness_host::*;
use harness_skills::{MemorySkills, Root, SkillStore};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

/// Memory scopes, with apps that may not save skills.
struct Withholding {
    inner: MemoryScopes,
    no_save: Mutex<BTreeSet<AppId>>,
}

impl ScopeResolver for Withholding {
    fn resolve(&self, capability: &CapabilityToken) -> Result<Caller, HostError> {
        self.inner.resolve(capability)
    }

    fn verify_user_action(
        &self,
        caller: &Caller,
        token: &UserActionToken,
        session: &SessionId,
        approval: &ApprovalId,
    ) -> bool {
        self.inner
            .verify_user_action(caller, token, session, approval)
    }

    fn may_save_skills(&self, app: &AppId) -> bool {
        !self.no_save.lock().unwrap().contains(app)
    }
}

const PRESET: &str = "id = \"saver\"\nversion = 1\nclass = \"interactive\"\n[persona]\nprompt = \"You help.\"\n[model]\nid = \"test:scripted\"\n[tools]\nallow = [\"now\", \"skill_save\"]\n[skills]\nsave = true\n[limits]\ntokens = 100000\nsteps = 8\nwall_ms = 60000\n[post_turn]\ntitle = \"off\"\n";

/// The tools the first request of a session of `app` offers, on a host
/// whose resolver withholds saving from `withheld`.
fn offered(app: &str, withheld: &[&str], answers: bool) -> Vec<String> {
    let skills = Arc::new(MemorySkills::new());
    skills.put(
        Root::Bundled,
        None,
        "tidy",
        "---\nname: tidy\ndescription: Tidy.\n---\nSteps.\n",
    );
    let clock = Arc::new(ManualClock::new(1_794_646_800_000));
    let spawner = Arc::new(MemorySpawner::new(clock.clone()));
    let model = Arc::new(ScriptedModel::default());
    let scopes: Arc<dyn ScopeResolver> = if answers {
        Arc::new(Withholding {
            inner: MemoryScopes::default(),
            no_save: Mutex::new(withheld.iter().map(|a| AppId::from(*a)).collect()),
        })
    } else {
        Arc::new(MemoryScopes::default())
    };
    let deps = Deps {
        store: Arc::new(harness_log::MemoryStore::new()),
        model: model.clone(),
        clients: Arc::new(MemoryClients::default()),
        scopes,
        blobs: Arc::new(MemoryBlobs::default()),
        spawner: spawner.clone(),
        clock,
        executor: Arc::new(InProcessExecutor::new(spawner.clone())),
        locale: Arc::new(FixedLocale),
        grants: None,
        files: None,
        skills: Some(skills as Arc<dyn SkillStore>),
        web: Default::default(),
        exec: None,
    };
    let mut cfg = memory_config();
    cfg.profile = Some(Profile::Standard);
    let host = Host::new(deps, cfg);
    let caller = Caller::app(app, AppKind::FirstParty);
    spawner
        .block_on(host.put_preset(&caller, PRESET.into()))
        .unwrap();
    let made = host.create_session(&caller, &PresetId::from("saver"), CreateOptions::default());
    let s = spawner.block_on(made).unwrap();
    model.text("Hello.");
    let input = Input {
        content: vec![Block::text("Hi")],
        client_ref: None,
    };
    spawner.block_on(host.send(&caller, &s, input)).unwrap();
    spawner.run();
    let reqs = model.requests.lock().unwrap();
    reqs[0].tools.iter().map(|t| t.name.clone()).collect()
}

#[test]
fn an_app_that_may_not_save_is_not_offered_skill_save() {
    assert!(offered("chat", &[], true).contains(&"skill_save".to_string()));
    let tools = offered("chat", &["chat"], true);
    assert!(!tools.contains(&"skill_save".to_string()), "{tools:?}");
    // Other tools are offered as before.
    assert!(tools.contains(&"now".to_string()));
    // Withholding one app leaves another as its preset says.
    assert!(offered("notes", &["chat"], true).contains(&"skill_save".to_string()));
}

#[test]
fn a_resolver_that_does_not_answer_lets_the_preset_decide() {
    assert!(offered("chat", &[], false).contains(&"skill_save".to_string()));
}

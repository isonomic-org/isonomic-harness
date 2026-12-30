// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `skill_save` is offered only to a session whose app may save skills
//! (`ScopeResolver::may_save_skills`), whatever its preset says; a
//! resolver that does not answer lets every app, as before.

#![allow(deprecated)]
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

    fn verify_answer_action(
        &self,
        caller: &Caller,
        token: &UserActionToken,
        session: &SessionId,
        question: &QuestionId,
    ) -> bool {
        self.inner
            .verify_answer_action(caller, token, session, question)
    }

    fn may_save_skills(&self, app: &AppId) -> bool {
        !self.no_save.lock().unwrap().contains(app)
    }
}

const PRESET: &str = "id = \"saver\"\nversion = 1\nclass = \"interactive\"\n[persona]\nprompt = \"You help.\"\n[model]\nid = \"test:scripted\"\n[tools]\nallow = [\"now\", \"skill_save\"]\n[skills]\nsave = true\n[limits]\ntokens = 100000\nsteps = 8\nwall_ms = 60000\n[post_turn]\ntitle = \"off\"\n";

struct Rig {
    host: Host,
    spawner: Arc<MemorySpawner>,
    model: Arc<ScriptedModel>,
    skills: Arc<MemorySkills>,
    no_save: Option<Arc<Withholding>>,
}

impl Rig {
    /// A host whose resolver withholds saving from `withheld`; with
    /// `answers` false, a resolver that leaves it to the default.
    fn new(withheld: &[&str], answers: bool) -> Self {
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
        let no_save = answers.then(|| {
            Arc::new(Withholding {
                inner: MemoryScopes::default(),
                no_save: Mutex::new(withheld.iter().map(|a| AppId::from(*a)).collect()),
            })
        });
        let scopes: Arc<dyn ScopeResolver> = match &no_save {
            Some(w) => w.clone(),
            None => Arc::new(MemoryScopes::default()),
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
            presets: Arc::new(harness_host::MemoryPresets::default()),
            grants: None,
            files: None,
            skills: Some(skills.clone() as Arc<dyn SkillStore>),
            web: Default::default(),
            exec: None,
            notifier: None,
            kits: Vec::new(),
            results: std::sync::Arc::new(harness_tools::MemoryResults::new()),
            desktop: None,
        };
        let mut cfg = memory_config();
        cfg.profile = Some(Profile::Standard);
        let host = Host::new(deps, cfg);
        Rig {
            host,
            spawner,
            model,
            skills,
            no_save,
        }
    }

    fn session(&self, app: &str) -> (Caller, SessionId) {
        let caller = Caller::app(app, AppKind::FirstParty);
        self.spawner
            .block_on(self.host.put_preset(&caller, PRESET.into()))
            .unwrap();
        let made =
            self.host
                .create_session(&caller, &PresetId::from("saver"), CreateOptions::default());
        (caller.clone(), self.spawner.block_on(made).unwrap())
    }

    fn send(&self, caller: &Caller, s: &SessionId, text: &str) {
        let input = Input {
            content: vec![Block::text(text)],
            client_ref: None,
            user_action: None,
            screen: false,
        };
        self.spawner
            .block_on(self.host.send(caller, s, input))
            .unwrap();
        self.spawner.run();
    }
}

/// The tools the first request of a session of `app` offers.
fn offered(app: &str, withheld: &[&str], answers: bool) -> Vec<String> {
    let r = Rig::new(withheld, answers);
    let (caller, s) = r.session(app);
    r.model.text("Hello.");
    r.send(&caller, &s, "Hi");
    let reqs = r.model.requests.lock().unwrap();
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

#[test]
fn a_session_opened_while_the_app_could_save_cannot_save_after() {
    let r = Rig::new(&[], true);
    let (caller, s) = r.session("chat");
    // The engine withholds saving from the app after the session opened.
    let w = r.no_save.as_ref().unwrap();
    w.no_save.lock().unwrap().insert(AppId::from("chat"));
    let input = Value::object([
        ("name", Value::from("fix-tests")),
        ("description", Value::from("Find why a test fails.")),
        ("text", Value::from("# Fix\n\n1. Run it alone.\n")),
    ]);
    let raw = serde_json::to_string(&input).unwrap();
    r.model.calls(&[("skill_save", raw.as_str())]);
    r.model.text("Could not save it.");
    r.send(&caller, &s, "Save what we learned.");
    let log = r
        .spawner
        .block_on(r.host.open_session(&caller, &s))
        .unwrap();
    assert!(log.approvals.is_empty(), "nobody is asked");
    let shell = Caller::shell();
    let approvals = r.spawner.block_on(r.host.list_approvals(&shell)).unwrap();
    assert!(approvals.is_empty());
    // Nothing was kept.
    let app = AppId::from("chat");
    assert!(!r.spawner.block_on(r.skills.taken(&app, "fix-tests")));
}

#[test]
fn the_memory_host_withholds_skill_save_per_app() {
    let mut cfg = memory_config();
    cfg.profile = Some(Profile::Standard);
    let skills = Arc::new(MemorySkills::new());
    skills.put(
        Root::Bundled,
        None,
        "tidy",
        "---\nname: tidy\ndescription: Tidy.\n---\nSteps.\n",
    );
    let m = MemoryHost::with_services(cfg, None, Some(skills as Arc<dyn SkillStore>));
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    m.block_on(m.host.put_preset(&a, PRESET.into())).unwrap();
    let offers = |m: &MemoryHost| {
        let s = m
            .block_on(
                m.host
                    .create_session(&a, &PresetId::from("saver"), CreateOptions::default()),
            )
            .unwrap();
        m.model.requests.lock().unwrap().clear();
        m.model.text("Hello.");
        let input = Input {
            content: vec![Block::text("Hi")],
            client_ref: None,
            user_action: None,
            screen: false,
        };
        m.block_on(m.host.send(&a, &s, input)).unwrap();
        let reqs = m.model.requests.lock().unwrap();
        reqs[0].tools.iter().any(|t| t.name == "skill_save")
    };
    assert!(offers(&m), "every app may save by default");
    m.scopes.allow_skill_save(&AppId::from("chat"), false);
    assert!(!offers(&m));
    m.scopes.allow_skill_save(&AppId::from("chat"), true);
    assert!(offers(&m));
}

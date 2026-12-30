// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `skill_save` through the host (`docs/skills.md`): it is offered only
//! where the preset allows it, every call asks whatever the autonomy level
//! and the grants say, the approval shows the whole text and offers
//! "once" only, and the saved skill is off: no session is offered it
//! until the person approves it in their skills list.

use harness_core::access::Scope;
use harness_core::display::SMALLEST_MODEL;
use harness_core::*;
use harness_host::*;
use harness_policy::Autonomy;
use harness_skills::{MemorySkills, Root, SkillStore};
use harness_toolkit::Standing;
use std::sync::Arc;

/// A preset: `skills` is the body of its `[skills]` table, `policy` the
/// body of its `[policy]` table.
fn preset(id: &str, skills: &str, policy: &str) -> String {
    format!(
        "id = \"{id}\"\nversion = 1\nclass = \"interactive\"\n[persona]\nprompt = \"You help.\"\n[model]\nid = \"test:scripted\"\n[tools]\nallow = [\"now\", \"skill_save\"]\n[skills]\n{skills}\n[limits]\ntokens = 100000\nsteps = 8\nwall_ms = 60000\n[policy]\n{policy}\n[post_turn]\ntitle = \"off\"\n"
    )
}

const SAVES: &str = "use = [\"bundled\", \"personal\"]\nsave = true";

fn store() -> Arc<MemorySkills> {
    let s = Arc::new(MemorySkills::new());
    let text = "---\nname: tidy\ndescription: Tidy a folder.\n---\nSteps.\n";
    s.put(Root::Bundled, None, "tidy", text);
    s
}

struct Bench {
    m: MemoryHost,
    a: Caller,
    shell: Caller,
    skills: Arc<MemorySkills>,
}

fn bench_with(profile: Option<Profile>, with_store: bool, ceiling: Autonomy) -> Bench {
    let mut cfg = memory_config();
    cfg.profile = profile;
    cfg.ceiling.autonomy = ceiling;
    let skills = store();
    let given = with_store.then(|| skills.clone() as Arc<dyn SkillStore>);
    let m = MemoryHost::with_services(cfg, None, given);
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let shell = m.caller(&m.shell_token());
    let b = Bench {
        m,
        a,
        shell,
        skills,
    };
    b.put(&preset("saver", SAVES, "autonomy = \"supervised\""));
    b
}

fn bench() -> Bench {
    bench_with(Some(Profile::Standard), true, Autonomy::Supervised)
}

fn save_input(name: &str, text: &str) -> String {
    let input = Value::object([
        ("name", Value::from(name)),
        ("description", Value::from("Find why a test fails.")),
        ("text", Value::from(text)),
    ]);
    serde_json::to_string(&input).unwrap()
}

impl Bench {
    fn put(&self, text: &str) {
        self.m
            .block_on(self.m.host.put_preset(&self.a, text.to_owned()))
            .unwrap();
    }

    fn create(&self, preset: &str, model: Option<&str>) -> SessionId {
        let opts = CreateOptions {
            model: model.map(str::to_owned),
            ..CreateOptions::default()
        };
        let made = self
            .m
            .host
            .create_session(&self.a, &PresetId::from(preset), opts);
        self.m.block_on(made).unwrap()
    }

    fn say(&self, s: &SessionId, text: &str) {
        let input = Input {
            content: vec![Block::text(text)],
            client_ref: None,
            user_action: None,
            screen: false,
        };
        self.m
            .block_on(self.m.host.send(&self.a, s, input))
            .unwrap();
    }

    /// The system prompt and the tools of the next turn's first request.
    fn offered(&self, s: &SessionId) -> (String, Vec<String>) {
        self.m.model.requests.lock().unwrap().clear();
        self.say(s, "Hi");
        let reqs = self.m.model.requests.lock().unwrap();
        let names = reqs[0].tools.iter().map(|t| t.name.clone()).collect();
        (reqs[0].system.clone(), names)
    }

    /// The model calls `skill_save`.
    fn propose(&self, s: &SessionId, name: &str, text: &str) {
        self.m
            .model
            .calls(&[("skill_save", &save_input(name, text))]);
        self.say(s, "Keep that as a skill.");
    }

    fn requests(&self, s: &SessionId) -> Vec<ApprovalRequest> {
        let log = self.m.log(s).into_iter();
        log.filter_map(|e| match e.event {
            Event::ApprovalRequest(r) => Some(r),
            _ => None,
        })
        .collect()
    }

    fn decisions(&self, s: &SessionId) -> Vec<ApprovalDecision> {
        let log = self.m.log(s).into_iter();
        log.filter_map(|e| match e.event {
            Event::ApprovalDecision(d) => Some(d),
            _ => None,
        })
        .collect()
    }

    fn results(&self, s: &SessionId) -> Vec<ToolResult> {
        let log = self.m.log(s).into_iter();
        log.filter_map(|e| match e.event {
            Event::ToolResult(r) => Some(r),
            _ => None,
        })
        .collect()
    }

    /// The person answers the newest request in the shell's sheet.
    fn decide(&self, s: &SessionId, decision: DecisionInput, remember: Option<Remember>) {
        let id = self.requests(s).last().unwrap().approval.clone();
        let t = self.m.user_action(&self.shell, s, &id);
        let done = self
            .m
            .host
            .decide_approval(&self.shell, s, &id, decision, remember, Some(t));
        self.m.block_on(done).unwrap();
    }

    fn enabled(&self) -> Vec<String> {
        let all = self.m.block_on(self.skills.enabled(&AppId::from("chat")));
        all.into_iter().map(|s| s.at.folder).collect()
    }
}

fn code(r: &ToolResult) -> Option<&str> {
    r.error.as_ref().map(|e| e.code.as_str())
}

fn text(r: &ToolResult) -> &str {
    match &r.content[0] {
        Block::Text { text } => text,
        other => panic!("{other:?}"),
    }
}

fn skills_scope() -> Scope {
    Scope {
        kind: ScopeKind::Skills,
        id: "personal".into(),
        label: "Your skills".into(),
    }
}

const TEXT: &str = "# Fix a failing test\n\n1. Run it alone.\n2. Read the first error.";

#[test]
fn skill_save_is_offered_only_where_the_preset_allows_it() {
    let saves = |b: &Bench, preset: &str, model: Option<&str>| {
        let (_, tools) = b.offered(&b.create(preset, model));
        tools.iter().any(|t| t == "skill_save")
    };
    let b = bench();
    assert!(saves(&b, "saver", None));
    // `save` is false, or not there: naming the tool in `tools.allow`
    // does not offer it, and a call to it is not run and asks nobody.
    b.put(&preset("reader", "use = [\"bundled\"]\nsave = false", ""));
    b.put(&preset("silent", "use = [\"bundled\"]", ""));
    for id in ["reader", "silent"] {
        assert!(!saves(&b, id, None), "{id}");
        let s = b.create(id, None);
        b.propose(&s, "fix-tests", TEXT);
        assert_ne!(b.results(&s)[0].outcome, ToolOutcome::Ok);
        assert!(b.requests(&s).is_empty());
    }
    // Saving without a catalog: the tool alone, and no section.
    b.put(&preset("writer", "save = true", ""));
    let (system, tools) = b.offered(&b.create("writer", None));
    assert_eq!(tools, ["now", "skill_save"]);
    assert!(!system.contains("## Skills"));
    // With a catalog: beside the catalog's tools.
    let (system, tools) = b.offered(&b.create("saver", None));
    assert_eq!(tools, ["now", "skill_save", "skill_view"]);
    assert!(system.contains("## Skills"));
    // The smallest model and a model that calls no tools get none.
    assert!(!saves(&b, "saver", Some(SMALLEST_MODEL)));
    b.m.model.without_tools("local:mute");
    assert!(!saves(&b, "saver", Some("local:mute")));
    // Low and an unknown profile get no skills, so no save either; a host
    // without a skill store has nowhere to save to.
    for profile in [Some(Profile::Low), None] {
        let b = bench_with(profile, true, Autonomy::Supervised);
        assert!(!saves(&b, "saver", None));
    }
    let b = bench_with(Some(Profile::Standard), false, Autonomy::Supervised);
    assert!(!saves(&b, "saver", None));
    assert!(saves(
        &bench_with(Some(Profile::Intel), true, Autonomy::Supervised),
        "saver",
        None
    ));
}

#[test]
fn a_save_asks_at_every_autonomy_level_whatever_the_grants_say() {
    let rows = [
        ("strict", ApprovalRule::Autonomy),
        ("supervised", ApprovalRule::Grant),
        ("trusted", ApprovalRule::Grant),
    ];
    // Longer than a result may be: the approval still shows all of it.
    let long = format!("{TEXT}\n{}", "One more step to take.\n".repeat(500));
    assert!(long.len() > 8 * 1024);
    for (level, rule) in rows {
        let b = bench_with(Some(Profile::Standard), true, Autonomy::Trusted);
        b.put(&preset("level", SAVES, &format!("autonomy = \"{level}\"")));
        // Standing grants that would cover the save if any grant could.
        for ask_first in [false, true] {
            b.m.grants.issue(Standing {
                app: AppId::from("chat"),
                effect: Effect::ModifiesData,
                scope: skills_scope(),
                ask_first,
            });
        }
        let s = b.create("level", None);
        b.propose(&s, "fix-tests", &long);
        let asked = b.requests(&s);
        assert_eq!(asked.len(), 1, "{level}");
        let req = &asked[0];
        assert_eq!(req.rule, rule, "{level}");
        assert_eq!(req.effects, [Effect::ModifiesData]);
        assert_eq!(req.scope, Some(skills_scope()));
        assert_eq!(req.reversible, Some(false));
        assert_eq!(req.remember, Some(Remember::Once), "{level}");
        let shown: Vec<(&str, &str)> = req
            .preview
            .iter()
            .map(|p| (p.label.as_str(), p.value.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("Name", "fix-tests"),
                ("Description", "Find why a test fails."),
                ("Instructions", long.trim()),
            ]
        );
        // Nothing is saved while the person has not answered.
        assert!(b.results(&s).is_empty());
        b.skills.approve("fix-tests");
        assert_eq!(b.enabled(), ["tidy"], "{level}");
    }
}

#[test]
fn an_allowed_save_is_for_that_call_only_and_the_skill_is_not_listed() {
    let b = bench();
    let s = b.create("saver", None);
    b.propose(&s, "fix-tests", TEXT);
    // Asking for longer than "once" is held to once: nothing is kept.
    b.decide(&s, DecisionInput::Allow, Some(Remember::Always));
    assert_eq!(b.decisions(&s)[0].decision, Decision::Allow);
    assert_eq!(b.decisions(&s)[0].remember, None);
    let done = &b.results(&s)[0];
    assert_eq!(done.outcome, ToolOutcome::Ok);
    assert!(text(done).starts_with("Proposed. fix-tests is saved as a personal skill that is off."));
    let meta = done.meta.clone().unwrap();
    assert_eq!(meta.get("skill").and_then(Value::as_str), Some("fix-tests"));
    assert_eq!(meta.get("state").and_then(Value::as_str), Some("proposed"));
    // The next save asks again, in the same session and the same turn.
    b.propose(&s, "read-logs", "Read the newest lines first.");
    assert_eq!(b.requests(&s).len(), 2);
    b.decide(&s, DecisionInput::Allow, Some(Remember::Session));
    assert_eq!(b.decisions(&s)[1].remember, None);
    b.propose(&s, "third-skill", "Steps.");
    assert_eq!(b.requests(&s).len(), 3);
    b.decide(&s, DecisionInput::Deny, None);
    // Saved and off: not enabled, not in the catalog of this session or
    // of a new one, and not loadable by either.
    assert_eq!(b.enabled(), ["tidy"]);
    let fresh = b.create("saver", None);
    for session in [&s, &fresh] {
        if session == &fresh {
            let (system, _) = b.offered(session);
            assert!(system.contains("- tidy:"));
            assert!(!system.contains("fix-tests") && !system.contains("read-logs"));
        }
        b.m.model
            .calls(&[("skill_view", "{\"name\":\"fix-tests\"}")]);
        b.say(session, "Load it.");
        let last = b.results(session).pop().unwrap();
        assert_eq!(code(&last), Some("skills.not_found"));
    }
    // The save itself set no flag: its result carries no skill's text.
    assert!(!harness_core::skills::personal_text(
        "skill_save",
        done.meta.as_ref()
    ));
    // The person approves one in their skills list: a new session lists
    // it, with the text they were shown.
    b.skills.approve("fix-tests");
    assert_eq!(b.enabled(), ["tidy", "fix-tests"]);
    let later = b.create("saver", None);
    let (system, _) = b.offered(&later);
    assert!(system.contains("- fix-tests: Find why a test fails."));
    assert!(!system.contains("read-logs"));
    b.m.model
        .calls(&[("skill_view", "{\"name\":\"fix-tests\"}")]);
    b.say(&later, "Load it.");
    let loaded = b.results(&later).pop().unwrap();
    assert!(text(&loaded).ends_with(TEXT));
    assert_eq!(
        loaded.meta.unwrap().get("hash").and_then(Value::as_str),
        meta.get("hash").and_then(Value::as_str)
    );
}

#[test]
fn a_denied_save_and_one_decided_without_a_person_store_nothing() {
    let b = bench();
    let s = b.create("saver", None);
    b.propose(&s, "fix-tests", TEXT);
    // No user-action token, and the owning app's own forged one.
    let id = b.requests(&s)[0].approval.clone();
    for token in [None, Some(UserActionToken("ua:forged".into()))] {
        let got = b.m.block_on(b.m.host.decide_approval(
            &b.shell,
            &s,
            &id,
            DecisionInput::Allow,
            None,
            token,
        ));
        assert_eq!(got, Err(HostError::MissingUserAction));
    }
    assert!(b.results(&s).is_empty());
    b.decide(&s, DecisionInput::Deny, None);
    let done = &b.results(&s)[0];
    assert_eq!(done.outcome, ToolOutcome::Denied);
    // Nothing is there to approve.
    b.skills.approve("fix-tests");
    assert_eq!(b.enabled(), ["tidy"]);
}

#[test]
fn a_save_that_cannot_work_is_a_result_and_asks_nobody() {
    let b = bench();
    let s = b.create("saver", None);
    let rows = [
        ("Fix Tests", TEXT, "skills.invalid"),
        ("../fix", TEXT, "skills.invalid"),
        ("personal", TEXT, "skills.invalid"),
        ("fix-tests", "", "skills.invalid"),
        ("fix-tests", "Step.\u{202e}", "skills.invalid"),
        // An enabled skill's name: a save shadows nothing.
        ("tidy", TEXT, "skills.exists"),
    ];
    for (name, body, want) in rows {
        b.propose(&s, name, body);
        let last = b.results(&s).pop().unwrap();
        assert_eq!(code(&last), Some(want), "{name:?}");
    }
    assert!(b.requests(&s).is_empty());
    // A name proposed before, still waiting for the person, and one the
    // person switched off: known only to the store, and refused before
    // anyone is asked all the same. The first save is kept.
    b.propose(&s, "fix-tests", TEXT);
    b.decide(&s, DecisionInput::Allow, None);
    let doc = "---\nname: retired\ndescription: Old.\n---\nSteps.\n";
    b.skills.put(Root::Personal, None, "retired", doc);
    b.skills.approve("retired");
    b.skills.switch(Root::Personal, "retired", false);
    let fresh = b.create("saver", None);
    for session in [&s, &fresh] {
        for name in ["fix-tests", "retired"] {
            let asked = b.requests(session).len();
            b.propose(session, name, "Other text.");
            let last = b.results(session).pop().unwrap();
            assert_eq!(code(&last), Some("skills.exists"), "{name}");
            assert_eq!(b.requests(session).len(), asked, "{name}");
        }
    }
    b.skills.approve("fix-tests");
    b.m.model
        .calls(&[("skill_view", "{\"name\":\"fix-tests\"}")]);
    let later = b.create("saver", None);
    b.say(&later, "Load it.");
    assert!(text(&b.results(&later).pop().unwrap()).ends_with(TEXT));
}

/// The same sessions on a host started anew over the same skill store.
fn restarted(b: &Bench, presets: &[String]) -> Bench {
    let given = b.skills.clone() as Arc<dyn SkillStore>;
    let m = MemoryHost::with_services(memory_config(), None, Some(given));
    for id in b.m.store.sessions() {
        let events = b.m.store.events(&id);
        m.block_on(SessionStore::append(&*m.store, &id, &events))
            .unwrap();
    }
    let metas = b.m.block_on(harness_log::all_meta(&*b.m.store, None));
    for meta in metas.unwrap() {
        m.block_on(SessionStore::put_meta(&*m.store, &meta))
            .unwrap();
    }
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let shell = m.caller(&m.shell_token());
    let skills = b.skills.clone();
    let b2 = Bench {
        m,
        a,
        shell,
        skills,
    };
    presets.iter().for_each(|p| b2.put(p));
    b2
}

#[test]
fn a_fork_and_a_reopened_session_keep_the_save_and_still_ask() {
    let b = bench();
    let reader = preset("reader", "use = [\"bundled\"]\nsave = false", "");
    b.put(&reader);
    let (s, r) = (b.create("saver", None), b.create("reader", None));
    // The parent saved once, allowed "always": nothing of that is kept.
    b.propose(&s, "fix-tests", TEXT);
    b.decide(&s, DecisionInput::Allow, Some(Remember::Always));
    b.say(&r, "Hi");
    let fork = |b: &Bench, of: &SessionId| {
        let turn = b.m.log(of).iter().rev().find_map(|e| e.turn.clone());
        let at = ForkPoint::AfterTurn(turn.unwrap());
        let made = b.m.host.fork_session(&b.a, of, at, ForkReason::Branch);
        b.m.block_on(made).unwrap()
    };
    // Each asks, for once only, and what it is allowed is kept off.
    let asks = |b: &Bench, session: &SessionId, name: &str| {
        let (_, tools) = b.offered(session);
        assert!(tools.iter().any(|t| t == "skill_save"), "{name}");
        for answer in [Remember::Always, Remember::Session] {
            let before = b.requests(session).len();
            b.propose(session, name, TEXT);
            let asked = b.requests(session);
            assert_eq!(asked.len(), before + 1, "{name}");
            let req = asked.last().unwrap();
            assert_eq!(req.scope, Some(skills_scope()));
            assert_eq!(req.remember, Some(Remember::Once));
            assert_eq!(req.preview[2].value, TEXT);
            // Denied first, however long the answer is meant to hold.
            b.decide(session, DecisionInput::Deny, Some(answer));
            assert_eq!(b.decisions(session).last().unwrap().remember, None);
        }
        b.propose(session, name, TEXT);
        b.decide(session, DecisionInput::Allow, Some(Remember::Always));
        assert_eq!(b.decisions(session).last().unwrap().remember, None);
        let done = b.results(session).pop().unwrap();
        assert_eq!(done.outcome, ToolOutcome::Ok, "{name}");
        assert_eq!(b.enabled(), ["tidy"], "{name}");
    };
    // Where the preset does not allow it, neither is offered the tool,
    // and a call to it is not run and asks nobody.
    let refused = |b: &Bench, session: &SessionId| {
        let (_, tools) = b.offered(session);
        assert!(!tools.iter().any(|t| t == "skill_save"));
        let asked = b.requests(session).len();
        b.propose(session, "sneaked", TEXT);
        let last = b.results(session).pop().unwrap();
        assert_ne!(last.outcome, ToolOutcome::Ok);
        assert_eq!(b.requests(session).len(), asked);
    };
    let (child, plain) = (fork(&b, &s), fork(&b, &r));
    asks(&b, &child, "from-a-fork");
    refused(&b, &plain);
    // A host started anew reads the sessions back from their logs.
    let b2 = restarted(&b, &[preset("saver", SAVES, ""), reader]);
    asks(&b2, &s, "after-reopening");
    asks(&b2, &child, "fork-reopened");
    refused(&b2, &r);
    refused(&b2, &plain);
    // And a fork made there, of a session read back.
    asks(&b2, &fork(&b2, &s), "fork-of-reopened");
    b2.skills.approve("sneaked");
    assert_eq!(b2.enabled(), ["tidy"]);
}

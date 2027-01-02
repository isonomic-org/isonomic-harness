// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Skills through the host (`docs/skills.md`): when a session gets a
//! catalog and the skill tools, when it gets nothing, which skills can be
//! loaded, and what a load records.

use harness_core::access::Scope;
use harness_core::display::SMALLEST_MODEL;
use harness_core::*;
use harness_host::*;
use harness_skills::{MemorySkills, Root, SkillStore};
use harness_toolkit::files::MemoryFs;
use harness_toolkit::Standing;
use std::sync::Arc;

const PRESET: &str = r#"
id = "helper"
version = 1
class = "interactive"
[persona]
prompt = "You help."
[model]
id = "test:scripted"
[tools]
allow = ["now", "skill_view", "skill_search"]
[kits]
use = ["files"]
[skills]
use = ["bundled", "personal"]
[limits]
tokens = 100000
steps = 8
wall_ms = 60000
"#;

fn doc(name: &str, summary: &str, kits: &str, body: &str) -> String {
    let kits = match kits {
        "" => String::new(),
        k => format!("  isonomic-kits: {k}\n"),
    };
    format!(
        "---\nname: {name}\ndescription: {summary}\nmetadata:\n  version: \"2\"\n{kits}---\n{body}\n"
    )
}

fn store(names: &[&str]) -> Arc<MemorySkills> {
    let s = Arc::new(MemorySkills::new());
    for n in names {
        let text = doc(
            n,
            &format!("How to do {n}."),
            "",
            &format!("Steps for {n}."),
        );
        s.put(Root::Bundled, None, n, &text);
    }
    s
}

struct Bench {
    m: MemoryHost,
    a: Caller,
}

fn bench(profile: Option<Profile>, skills: Option<Arc<MemorySkills>>, files: bool) -> Bench {
    let mut cfg = memory_config();
    cfg.profile = profile;
    let fs = files.then(|| {
        let fs = Arc::new(MemoryFs::new());
        fs.link("chat", "f1", "Design", false);
        fs
    });
    let skills = skills.map(|s| s as Arc<dyn SkillStore>);
    let m = MemoryHost::with_services(cfg, fs, skills);
    if files {
        m.grants.issue(Standing {
            app: AppId::from("chat"),
            effect: Effect::ReadsPrivateData,
            scope: Scope {
                kind: ScopeKind::Folder,
                id: "f1".into(),
                label: "Design".into(),
            },
            ask_first: false,
        });
    }
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    m.block_on(m.host.put_preset(&a, PRESET.to_owned()))
        .unwrap();
    Bench { m, a }
}

impl Bench {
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

    fn call(&self, s: &SessionId, tool: &str, input: &str) -> ToolResult {
        self.m.model.calls(&[(tool, input)]);
        self.say(s, "Go on.");
        let log = self.m.log(s);
        let last = log.into_iter().rev().find_map(|e| match e.event {
            Event::ToolResult(r) => Some(r),
            _ => None,
        });
        last.unwrap()
    }
}

fn text(r: &ToolResult) -> &str {
    match &r.content[0] {
        Block::Text { text } => text,
        other => panic!("{other:?}"),
    }
}

fn code(r: &ToolResult) -> Option<&str> {
    r.error.as_ref().map(|e| e.code.as_str())
}

fn has_skills(offer: &(String, Vec<String>)) -> bool {
    let tool = offer.1.iter().any(|n| n.starts_with("skill_"));
    let section = offer.0.contains("## Skills");
    assert_eq!(tool, section, "the section and skill_view come together");
    section
}

#[test]
fn with_no_skill_offered_there_is_no_section_and_neither_tool() {
    let two = || Some(store(&["tidy-files", "review-code"]));
    let standard = Some(Profile::Standard);
    // No skill store; a store with nothing enabled.
    for skills in [None, Some(store(&[]))] {
        let b = bench(standard.clone(), skills, false);
        let got = b.offered(&b.create("helper", None));
        assert!(!has_skills(&got));
        assert_eq!(got.0.lines().next(), Some("You help."));
        // Naming the tools in `tools.allow` does not offer them.
        assert_eq!(got.1, ["now"]);
    }
    // A preset with no `[skills]`.
    let b = bench(standard.clone(), two(), false);
    assert!(!has_skills(&b.offered(&b.create("test", None))));
    assert!(has_skills(&b.offered(&b.create("helper", None))));
    // Nothing the preset's `use` admits, and nothing whose kits are offered.
    let apps = Arc::new(MemorySkills::new());
    apps.put(
        Root::App,
        Some("chat"),
        "drafts",
        &doc("drafts", "D", "", "x"),
    );
    apps.put(Root::Bundled, None, "run", &doc("run", "R", "shell", "x"));
    let b = bench(standard.clone(), Some(apps), false);
    assert!(!has_skills(&b.offered(&b.create("helper", None))));
    // Low, an unknown profile, the smallest model, a model without tools.
    for profile in [Some(Profile::Low), None] {
        let b = bench(profile, two(), false);
        assert!(!has_skills(&b.offered(&b.create("helper", None))));
    }
    let b = bench(standard.clone(), two(), false);
    assert!(!has_skills(
        &b.offered(&b.create("helper", Some(SMALLEST_MODEL)))
    ));
    b.m.model.without_tools("local:mute");
    let mute = b.create("helper", Some("local:mute"));
    assert!(!has_skills(&b.offered(&mute)));
    // A skill tool called where none is offered is not run.
    let s = b.create("test", None);
    let r = b.call(&s, "skill_view", "{\"name\":\"tidy-files\"}");
    assert_ne!(r.outcome, ToolOutcome::Ok);
}

#[test]
fn the_catalog_is_the_prompt_s_last_section_and_brings_skill_view() {
    let skills = store(&["tidy-files", "review-code"]);
    let b = bench(Some(Profile::Standard), Some(skills.clone()), false);
    let s = b.create("helper", None);
    let want = "## Skills\nInstructions for kinds of task. Before a task one fits, load it with skill_view.\n- review-code: How to do review-code.\n- tidy-files: How to do tidy-files.";
    let recorded = b.m.log(&s).into_iter().find_map(|e| match e.event {
        Event::System(sys) if sys.origin == SystemOrigin::Preset => Some(sys.text),
        _ => None,
    });
    assert_eq!(recorded.unwrap(), format!("You help.\n\n{want}"));
    let (system, tools) = b.offered(&s);
    assert!(system.starts_with(&format!("You help.\n\n{want}")));
    assert_eq!(tools, ["now", "skill_view"]);
    let r = b.call(&s, "skill_view", "{\"name\":\"tidy-files\"}");
    assert_eq!(r.outcome, ToolOutcome::Ok);
    assert_eq!(
        text(&r),
        "Skill tidy-files (bundled): part 1 of 1.\n\nSteps for tidy-files."
    );
    // The catalog is fixed for the session: a skill enabled later is not
    // added to it, in this turn or after the tools change.
    let late = doc("late", "Late", "", "L");
    skills.put(Root::Bundled, None, "late", &late);
    let (system, _) = b.offered(&s);
    assert!(!system.contains("late"));
    let r = b.call(&s, "skill_view", "{\"name\":\"late\"}");
    assert_eq!(code(&r), Some("skills.not_found"));
    // A new session sees it.
    assert!(b
        .offered(&b.create("helper", None))
        .0
        .contains("- late: Late"));
}

#[test]
fn skill_search_comes_only_when_the_catalog_leaves_skills_out() {
    let names: Vec<String> = (0..10).map(|i| format!("skill-{i:02}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let b = bench(Some(Profile::Intel), Some(store(&names)), false);
    let s = b.create("helper", None);
    let (system, tools) = b.offered(&s);
    assert_eq!(tools, ["now", "skill_search", "skill_view"]);
    let catalog = &system[system.find("## Skills").unwrap()..];
    let catalog = catalog.split("\n\n").next().unwrap();
    assert!(catalog.len() <= 600, "{}", catalog.len());
    assert_eq!(
        catalog
            .lines()
            .filter(|l| l.starts_with("- skill-"))
            .count(),
        8
    );
    assert!(catalog.ends_with("- 2 more: find them with skill_search."));
    // A skill off the catalog's lines is found and loaded.
    let found = b.call(&s, "skill_search", "{\"query\":\"skill-09\"}");
    assert!(text(&found).contains("- skill-09: How to do skill-09."));
    let r = b.call(&s, "skill_view", "{\"name\":\"skill-09\"}");
    assert_eq!(r.outcome, ToolOutcome::Ok);
    // Eight fit on the standard profile, so there is nothing to search.
    let b = bench(Some(Profile::Standard), Some(store(&names[..8])), false);
    assert_eq!(
        b.offered(&b.create("helper", None)).1,
        ["now", "skill_view"]
    );
}

#[test]
fn a_skill_needing_a_kit_that_is_not_offered_is_not_listed_and_cannot_be_loaded() {
    let make = || {
        let s = store(&["plain"]);
        s.put(
            Root::Bundled,
            None,
            "tidy",
            &doc("tidy", "Tidy", "files", "T"),
        );
        s.put(Root::Bundled, None, "run", &doc("run", "Run", "shell", "R"));
        s.put(
            Root::Bundled,
            None,
            "both",
            &doc("both", "B", "files shell", "B"),
        );
        s
    };
    // No kit is offered: only the skill that needs none.
    let b = bench(Some(Profile::Standard), Some(make()), false);
    let s = b.create("helper", None);
    let (system, _) = b.offered(&s);
    assert!(system.contains("- plain:"));
    for name in ["tidy", "run", "both"] {
        assert!(!system.contains(&format!("- {name}")), "{name}");
        let r = b.call(&s, "skill_view", &format!("{{\"name\":\"{name}\"}}"));
        assert_eq!(code(&r), Some("skills.not_found"), "{name}");
        let found = b.call(&s, "skill_search", &format!("{{\"query\":\"{name}\"}}"));
        assert!(!text(&found).contains(&format!("- {name}:")), "{name}");
    }
    // The files kit is offered: the skill that needs files, and no other.
    let skills = make();
    let b = bench(Some(Profile::Standard), Some(skills.clone()), true);
    let s = b.create("helper", None);
    let (system, tools) = b.offered(&s);
    assert!(tools.contains(&"read_file".to_string()));
    assert!(system.contains("- plain:") && system.contains("- tidy: Tidy"));
    assert!(!system.contains("- run") && !system.contains("- both"));
    let r = b.call(&s, "skill_view", "{\"name\":\"tidy\"}");
    assert_eq!(r.outcome, ToolOutcome::Ok);
    for name in ["run", "both"] {
        let r = b.call(&s, "skill_view", &format!("{{\"name\":\"{name}\"}}"));
        assert_eq!(code(&r), Some("skills.not_found"), "{name}");
    }
    // A skill that starts to need another kit after the session began is
    // judged as it is when it is loaded.
    skills.put(
        Root::Bundled,
        None,
        "tidy",
        &doc("tidy", "Tidy", "files shell", "T"),
    );
    let r = b.call(&s, "skill_view", "{\"name\":\"tidy\"}");
    assert_eq!(code(&r), Some("skills.not_found"));
}

#[test]
fn a_load_records_the_skill_and_every_part_fits_the_cap() {
    let skills = store(&[]);
    let body: String = (1..=120)
        .map(|i| format!("Step {i}: check the next file.\n"))
        .collect();
    skills.put(Root::Bundled, None, "long", &doc("long", "Long", "", &body));
    skills.put_file(Root::Bundled, "long", "references/forms.md", "Forms\n");
    let b = bench(Some(Profile::Intel), Some(skills.clone()), false);
    let s = b.create("helper", None);
    let first = b.call(&s, "skill_view", "{\"name\":\"long\"}");
    let meta = first.meta.clone().unwrap();
    let field = |k: &str| meta.get(k).and_then(Value::as_str).map(str::to_owned);
    assert_eq!(field("skill").as_deref(), Some("long"));
    assert_eq!(field("root").as_deref(), Some("bundled"));
    assert_eq!(field("version").as_deref(), Some("2"));
    let stored = b.m.block_on(skills.enabled(&AppId::from("chat")));
    assert_eq!(field("hash"), Some(stored[0].hash.clone()));
    let Some(Value::Number(Number::Unsigned(parts))) = meta.get("parts") else {
        panic!("{meta:?}");
    };
    assert!(*parts > 1);
    // The parts join back to the instructions; each result is in the cap.
    let mut joined = String::new();
    // Part 1 is the first load: loading it again would give the stub.
    for part in 1..=*parts {
        let r = match part {
            1 => first.clone(),
            _ => b.call(
                &s,
                "skill_view",
                &format!("{{\"name\":\"long\",\"part\":{part}}}"),
            ),
        };
        let shown = text(&r);
        assert!(shown.len() <= 2 * 1024, "{}", shown.len());
        assert!(r.truncated.is_none());
        let (head, rest) = shown.split_once("\n\n").unwrap();
        assert!(head.starts_with(&format!("Skill long (bundled): part {part} of {parts}.")));
        assert_eq!(head.contains("Next: part"), part < *parts);
        let chunk = match part == *parts {
            true => rest
                .strip_suffix("\n\nFiles, shown with file: references/forms.md")
                .unwrap(),
            false => rest,
        };
        joined.push_str(chunk);
    }
    assert_eq!(joined, body.trim());
    let none = b.call(&s, "skill_view", "{\"name\":\"long\",\"part\":99}");
    assert_eq!(code(&none), Some("skills.part"));
    // A file of the skill, and names that are not its files.
    let file = b.call(
        &s,
        "skill_view",
        "{\"name\":\"long\",\"file\":\"references/forms.md\"}",
    );
    assert_eq!(
        text(&file),
        "Skill long (bundled), file references/forms.md: part 1 of 1.\n\nForms\n"
    );
    let script = b.call(
        &s,
        "skill_view",
        "{\"name\":\"long\",\"file\":\"scripts/run.sh\"}",
    );
    assert_eq!(code(&script), Some("skills.file"));
    let up = b.call(
        &s,
        "skill_view",
        "{\"name\":\"long\",\"file\":\"references/../SKILL.md\"}",
    );
    assert_eq!(code(&up), Some("skills.file"));
    let gone = b.call(
        &s,
        "skill_view",
        "{\"name\":\"long\",\"file\":\"assets/none.txt\"}",
    );
    assert_eq!(code(&gone), Some("skills.no_file"));
    // The store was told the skill was used.
    assert!(b.m.block_on(skills.enabled(&AppId::from("chat")))[0]
        .last_used
        .is_some());
}

#[test]
fn a_fork_loads_what_its_parent_could_and_a_switched_off_skill_is_gone() {
    let skills = store(&["tidy-files"]);
    let b = bench(Some(Profile::Standard), Some(skills.clone()), false);
    let s = b.create("helper", None);
    b.say(&s, "Hi");
    let turn =
        b.m.log(&s)
            .iter()
            .rev()
            .find_map(|e| e.turn.clone())
            .unwrap();
    let fork =
        b.m.host
            .fork_session(&b.a, &s, ForkPoint::AfterTurn(turn), ForkReason::Branch);
    let fork = b.m.block_on(fork).unwrap();
    let r = b.call(&fork, "skill_view", "{\"name\":\"tidy-files\"}");
    assert_eq!(r.outcome, ToolOutcome::Ok);
    let missing = b.call(&fork, "skill_view", "{\"name\":\"nothing\"}");
    assert_eq!(code(&missing), Some("skills.not_found"));
    assert!(text(&missing).contains("Skills: tidy-files."));
    skills.switch(Root::Bundled, "tidy-files", false);
    let off = b.call(&s, "skill_view", "{\"name\":\"tidy-files\"}");
    assert_eq!(code(&off), Some("skills.not_found"));
}

#[path = "skills/messages.rs"]
mod messages;

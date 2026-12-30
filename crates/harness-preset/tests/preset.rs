// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Presets: the reference presets, diagnostics, profile paths and ceilings.

use harness_core::*;
use harness_policy::{Autonomy, Limits};
use harness_preset::*;

fn errors(text: &str) -> Vec<(String, String)> {
    parse(text)
        .diagnostics
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| (d.path, d.message))
        .collect()
}

#[test]
fn reference_presets_validate_cleanly() {
    let all = builtins();
    assert_eq!(all.len(), BUILTIN_IDS.len());
    for (id, (_, parsed)) in BUILTIN_IDS.iter().zip(&all) {
        assert!(
            parsed.diagnostics.is_empty(),
            "{id}: {:?}",
            parsed.diagnostics
        );
        let p = parsed.preset.as_ref().unwrap();
        assert_eq!(p.reference.id, PresetId::from(*id));
        assert!(p.reference.version >= 1);
        // The helper's preset is the one that is not interactive.
        let class = match *id {
            "delegate" => SessionClass::Delegated,
            _ => SessionClass::Interactive,
        };
        assert_eq!(p.class, class);
        assert!(!p.system_prompt().is_empty());
    }
    let (_, chat) = builtin("chat").unwrap();
    let chat = chat.preset.unwrap();
    assert_eq!(chat.prompt.len(), 2);
    assert_eq!(chat.prompt[0].id, "persona");
    assert!(chat
        .system_prompt()
        .contains("\n\nUse a tool only when it helps."));
    assert!(!chat.system_prompt().contains('\\'));
    assert_eq!(chat.reference.version, 9);
    assert_eq!(chat.kits, ["files"]);
    assert_eq!(chat.model.max_output_tokens, 1024);
    assert!(chat.prompt[0].text.trim_end().ends_with(
        "Keep answers short: lead with the answer and use at most a few short \
         paragraphs or a short list, unless the person asks for more detail."
    ));
    // Without tools, the tools and approvals section is left out, and
    // nothing in what remains speaks of tools, approvals or asking back.
    let plain = chat.system_prompt_for(false);
    assert_eq!(plain, chat.prompt[0].text.trim_end());
    for word in ["tool", "approv", "unclear", "clarif"] {
        assert!(!plain.to_lowercase().contains(word), "{word} in {plain}");
    }
    assert_eq!(chat.system_prompt_for(true), chat.system_prompt());
    assert_eq!(
        chat.tools.allow,
        [
            "ask_user",
            "todo",
            "plan",
            "now",
            "connections",
            "connection_read",
            "connection_act"
        ]
    );
    assert_eq!(chat.limits.steps, Some(24));
    assert_eq!(chat.policy.policy.autonomy, Autonomy::Supervised);
    assert_eq!(chat.model.params().reasoning, Reasoning::Low);
    assert!(builtin("nope").is_none());
}

#[test]
fn title_path_by_profile() {
    let chat = builtin("chat").unwrap().1.preset.unwrap();
    assert_eq!(chat.title_path(Some(&Profile::Intel)), TitlePath::Heuristic);
    assert_eq!(
        chat.title_path(Some(&Profile::Low)),
        TitlePath::Model("local:smallest".into())
    );
    assert_eq!(
        chat.title_path(Some(&Profile::Standard)),
        TitlePath::Model("local:default".into())
    );
    assert_eq!(
        chat.title_path(None),
        TitlePath::Model("local:default".into())
    );
    let panel = builtin("assistant-panel").unwrap().1.preset.unwrap();
    assert_eq!(panel.title_path(Some(&Profile::High)), TitlePath::Off);
    let mut low = chat.clone();
    low.model.title_model = None;
    assert_eq!(low.title_path(Some(&Profile::Low)), TitlePath::Heuristic);
}

#[test]
fn summaries_by_profile() {
    let chat = builtin("chat").unwrap().1.preset.unwrap();
    assert!(!chat.compaction.summaries_allowed(Some(&Profile::Intel)));
    assert!(chat.compaction.summaries_allowed(Some(&Profile::Low)));
    assert!(chat.compaction.summaries_allowed(None));
    let panel = builtin("assistant-panel").unwrap().1.preset.unwrap();
    assert!(!panel.compaction.summaries_allowed(Some(&Profile::High)));
}

#[test]
fn a_minimal_preset_gets_defaults() {
    let p = parse("id = \"mine\"\nversion = 3\n[persona]\nprompt = \"Hi.\"\n");
    assert!(!p.has_errors(), "{:?}", p.diagnostics);
    let p = p.preset.unwrap();
    assert_eq!(p.name, "mine");
    assert_eq!(p.reference.version, 3);
    assert_eq!(p.title, TitleMode::Auto);
    assert_eq!(p.context.location, LocationMode::OptIn);
    assert!(p.tools.client);
    assert_eq!(p.limits, Limits::default());
    assert_eq!(p.policy.max_calls_per_step, 8);
}

#[test]
fn calls_per_step_are_one_to_sixty_four() {
    let with = |n: i64| {
        format!("id = \"mine\"\nversion = 1\n[persona]\nprompt = \"Hi.\"\n[policy]\nmax_calls_per_step = {n}\n")
    };
    for bad in [0, 65, -1] {
        let e = errors(&with(bad));
        assert!(
            e.iter().any(|(p, _)| p == "policy.max_calls_per_step"),
            "{bad}: {e:?}"
        );
    }
    let p = parse(&with(2)).preset.unwrap();
    assert_eq!(p.policy.max_calls_per_step, 2);
}

#[test]
fn invalid_presets_keep_their_diagnostics() {
    // Syntax errors point at a line and column.
    let p = parse("id = \"x\"\nversion = \n");
    assert!(p.preset.is_none());
    assert_eq!(p.diagnostics.len(), 1);
    assert_eq!(p.diagnostics[0].path, "2:11");

    // Unknown keys are errors.
    let e = errors("id = \"x\"\nversion = 1\ncolour = \"red\"\n");
    assert_eq!(e.len(), 1);
    assert!(e[0].1.contains("colour"), "{e:?}");

    let e = errors(
        r#"
id = "Bad Id"
version = 0
class = "sometimes"
[[prompt]]
id = "a"
text = "x"
[[prompt]]
id = "a"
text = " "
[model]
reasoning = "maximum"
[tools]
allow = ["send"]
[limits]
steps = 0
[policy]
autonomy = "wild"
allow_outward = ["post"]
[context]
location = "always"
[post_turn]
title = "sometimes"
[compaction]
trim_over_bytes = 100
head_bytes = 80
tail_bytes = 40
[[wake]]
on = "schedule"
spec = "hourly"
"#,
    );
    let paths: Vec<&str> = e.iter().map(|(p, _)| p.as_str()).collect();
    for want in [
        "id",
        "version",
        "class",
        "prompt[1].id",
        "prompt[1].text",
        "model.reasoning",
        "limits.steps",
        "policy.autonomy",
        "policy.allow_outward[0]",
        "context.location",
        "post_turn.title",
        "compaction",
        "wake",
    ] {
        assert!(paths.contains(&want), "missing {want} in {paths:?}");
    }
    let (_, autonomy) = e.iter().find(|(p, _)| p == "policy.autonomy").unwrap();
    assert!(autonomy.contains("strict, supervised, trusted"));
}

// T-PRM-03-1
#[test]
fn unknown_autonomy_word_is_refused() {
    let text = "id = \"p\"\nversion = 1\nclass = \"interactive\"\n[[prompt]]\nid = \"a\"\ntext = \"Hi.\"\n[policy]\nautonomy = \"yolo\"\n";
    let parsed = parse(text);
    assert!(parsed.preset.is_none());
    let e = errors(text);
    assert_eq!(e.len(), 1, "{e:?}");
    assert_eq!(e[0].0, "policy.autonomy");
    let zero = text.replace("autonomy = \"yolo\"", "approval_timeout_ms = 0");
    let e = errors(&zero);
    assert_eq!(e.len(), 1, "{e:?}");
    assert_eq!(e[0].0, "policy.approval_timeout_ms");
}

#[test]
fn warnings_do_not_block() {
    let p = parse("id = \"auto\"\nversion = 1\nclass = \"autonomous\"\n");
    assert!(!p.has_errors());
    assert!(p.preset.is_some());
    let paths: Vec<&str> = p.diagnostics.iter().map(|d| d.path.as_str()).collect();
    assert_eq!(paths, ["prompt", "wake"]);
}

#[test]
fn app_presets_may_only_tighten() {
    let ceiling = Ceiling {
        limits: Limits {
            tokens: Some(100_000),
            steps: Some(16),
            wall_ms: None,
            cost_micros: None,
        },
        autonomy: Autonomy::Supervised,
    };
    let chat = builtin("chat").unwrap().1.preset.unwrap();
    let d = chat.check_ceiling(&ceiling);
    let paths: Vec<&str> = d.iter().map(|d| d.path.as_str()).collect();
    assert_eq!(paths, ["limits.tokens", "limits.steps"]);

    let panel = builtin("assistant-panel").unwrap().1.preset.unwrap();
    assert!(panel.check_ceiling(&ceiling).is_empty());
    let mut trusted = panel.clone();
    trusted.policy.policy.autonomy = Autonomy::Trusted;
    assert_eq!(trusted.check_ceiling(&ceiling)[0].path, "policy.autonomy");
    // Pre-approving an outward tool is refused under a ceiling below
    // trusted, and passes under trusted.
    let mut pre = panel.clone();
    pre.policy.policy.allow_outward = vec!["send_email".into()];
    assert_eq!(pre.check_ceiling(&ceiling)[0].path, "policy.allow_outward");
    let open_ceiling = Ceiling {
        autonomy: Autonomy::Trusted,
        ..ceiling
    };
    assert!(pre.check_ceiling(&open_ceiling).is_empty());
    // No limit at all is not a tightening.
    let mut open = panel.clone();
    open.limits.steps = None;
    assert_eq!(open.check_ceiling(&ceiling)[0].path, "limits.steps");
    assert_eq!(chat.effective_limits(&ceiling.limits).tokens, Some(100_000));
}

#[test]
fn the_chat_preset_offers_the_four_starter_widgets_where_capable() {
    let chat = builtin("chat").unwrap().1.preset.unwrap();
    let starters = ["show_table", "show_steps", "show_metrics", "show_chart"];
    assert_eq!(chat.display.tools, starters);
    assert!(chat.display.enabled);
    let names = |profile: Option<Profile>, model: &str| -> Vec<String> {
        let tools = chat.display_tools(profile.as_ref(), model);
        tools.into_iter().map(|t| t.name).collect()
    };
    assert_eq!(names(Some(Profile::Standard), "local:default"), starters);
    assert_eq!(names(Some(Profile::Intel), "local:default"), starters);
    assert!(names(Some(Profile::Low), "local:default").is_empty());
    assert!(names(Some(Profile::Standard), "local:smallest").is_empty());
    assert!(names(None, "local:default").is_empty());
    let test = builtin("test").unwrap().1.preset.unwrap();
    assert!(test.display.tools.is_empty() && test.display.enabled);
}

#[test]
fn display_tools_must_be_known_and_few() {
    let unknown = errors("id = \"x\"\nversion = 1\n[display]\ntools = [\"show_map\"]\n");
    assert_eq!(
        unknown,
        [(
            "display.tools[0]".to_owned(),
            "\"show_map\" is not a display widget".to_owned()
        )]
    );
    let five = "id = \"x\"\nversion = 1\n[display]\ntools = [\"show_table\", \"show_steps\", \"show_metrics\", \"show_chart\", \"show_table\"]\n";
    assert!(errors(five).is_empty(), "five is the most");
    let parsed = parse(five);
    let warned: Vec<&str> = parsed
        .diagnostics
        .iter()
        .filter(|d| d.path.starts_with("display"))
        .map(|d| d.path.as_str())
        .collect();
    assert_eq!(warned, ["display.tools[4]"], "a duplicate warns");
    assert_eq!(parsed.preset.unwrap().display.tools.len(), 4);
    let six = five.replace("\"show_table\"]", "\"show_table\", \"show_steps\"]");
    assert_eq!(
        errors(&six),
        [(
            "display.tools".to_owned(),
            "an interactive preset offers at most 5 display tools".to_owned()
        )]
    );
    let off =
        parse("id = \"x\"\nversion = 1\n[display]\ntools = [\"show_table\"]\nenabled = false\n");
    let off = off.preset.unwrap();
    assert!(off
        .display_tools(Some(&Profile::High), "local:default")
        .is_empty());
    let typo = errors("id = \"x\"\nversion = 1\n[display]\ntool = []\n");
    assert_eq!(typo.len(), 1, "{typo:?}");
}

#[test]
fn chat_lists_four_ask_tools_and_waits_ten_minutes_for_its_app() {
    let chat = builtin("chat").unwrap().1.preset.unwrap();
    let asks = ["ask_form", "ask_decisions", "ask_time_slot", "ask_period"];
    assert_eq!(chat.ask.tools, asks);
    assert!(chat.ask.enabled);
    assert_eq!(chat.policy.client_timeout_ms, 600_000);
    assert!(chat.tools.allow.contains(&"ask_user".to_owned()));
    let names = |profile: Option<Profile>, model: &str| chat.ask_tools(profile.as_ref(), model);
    assert_eq!(names(Some(Profile::Standard), "local:default"), asks);
    assert_eq!(names(Some(Profile::Intel), "local:default"), asks);
    assert_eq!(names(Some(Profile::High), "local:default"), asks);
    assert!(names(Some(Profile::Low), "local:default").is_empty());
    assert!(names(Some(Profile::Standard), "local:smallest").is_empty());
    assert!(names(Some(Profile::Other("tiny".into())), "local:default").is_empty());
    assert!(names(None, "local:default").is_empty());
    // Other presets list none and keep their own client timeout.
    let test = builtin("test").unwrap().1.preset.unwrap();
    assert!(test.ask.tools.is_empty() && test.ask.enabled);
    let panel = builtin("assistant-panel").unwrap().1.preset.unwrap();
    assert!(panel.ask.tools.is_empty());
    assert_eq!(panel.policy.client_timeout_ms, 30_000);
    let plain = parse("id = \"x\"\nversion = 1\n").preset.unwrap();
    assert!(plain.ask.tools.is_empty() && plain.ask.enabled);
    assert_eq!(plain.policy.client_timeout_ms, 60_000);
}

#[test]
fn ask_tools_must_be_known_and_few() {
    let unknown = errors("id = \"x\"\nversion = 1\n[ask]\ntools = [\"ask_map\"]\n");
    assert_eq!(
        unknown,
        [(
            "ask.tools[0]".to_owned(),
            "\"ask_map\" is not an ask widget".to_owned()
        )]
    );
    let user = errors("id = \"x\"\nversion = 1\n[ask]\ntools = [\"ask_user\"]\n");
    assert_eq!(user.len(), 1, "ask_user is an engine tool: {user:?}");
    let four = "id = \"x\"\nversion = 1\n[ask]\ntools = [\"ask_form\", \"ask_decisions\", \"ask_time_slot\", \"ask_form\"]\n";
    assert!(errors(four).is_empty());
    let parsed = parse(four);
    let warned: Vec<&str> = parsed
        .diagnostics
        .iter()
        .filter(|d| d.path.starts_with("ask"))
        .map(|d| d.path.as_str())
        .collect();
    assert_eq!(warned, ["ask.tools[3]"], "a duplicate warns");
    assert_eq!(parsed.preset.unwrap().ask.tools.len(), 3);
    let five = "id = \"x\"\nversion = 1\n[ask]\ntools = [\"ask_form\", \"ask_decisions\", \"ask_time_slot\", \"ask_period\", \"ask_amount\"]\n";
    assert!(errors(five).is_empty(), "five is the most");
    let six = five.replace("\"ask_amount\"]", "\"ask_amount\", \"ask_form\"]");
    assert_eq!(
        errors(&six),
        [(
            "ask.tools".to_owned(),
            "an interactive preset offers at most 5 ask tools".to_owned()
        )]
    );
    let autonomous = six.replace("version = 1\n", "version = 1\nclass = \"autonomous\"\n");
    assert!(
        !errors(&autonomous)
            .iter()
            .any(|(p, _)| p.starts_with("ask")),
        "the limit is for interactive presets"
    );
    let off = parse("id = \"x\"\nversion = 1\n[ask]\ntools = [\"ask_form\"]\nenabled = false\n");
    let off = off.preset.unwrap();
    assert!(off
        .ask_tools(Some(&Profile::High), "local:default")
        .is_empty());
    let typo = errors("id = \"x\"\nversion = 1\n[ask]\ntool = []\n");
    assert_eq!(typo.len(), 1, "{typo:?}");
}

#[test]
fn kits_must_be_known() {
    let unknown = errors("id = \"x\"\nversion = 1\n[kits]\nuse = [\"files\", \"teleport\"]\n");
    assert_eq!(
        unknown,
        [(
            "kits.use[1]".to_owned(),
            "\"teleport\" is not a tool kit".to_owned()
        )]
    );
    let twice = parse("id = \"x\"\nversion = 1\n[kits]\nuse = [\"files\", \"web\", \"files\"]\n");
    let warned: Vec<&str> = twice
        .diagnostics
        .iter()
        .filter(|d| d.path.starts_with("kits"))
        .map(|d| d.path.as_str())
        .collect();
    assert_eq!(warned, ["kits.use[2]"], "a duplicate warns");
    assert_eq!(twice.preset.unwrap().kits, ["files", "web"]);
}

#[test]
fn skills_are_off_by_default_and_take_roots_and_names() {
    for (_, built) in harness_preset::builtins() {
        let p = built.preset.unwrap();
        assert!(
            p.skills.sources.is_empty() && !p.skills.save,
            "{:?}",
            p.reference
        );
    }
    let head = "id = \"x\"\nversion = 1\n[skills]\n";
    let p = parse(&format!("{head}use = [\"bundled\"]\nsave = false\n"));
    assert_eq!(p.preset.unwrap().skills.sources, ["bundled"]);
    let mixed = parse(&format!(
        "{head}use = [\"code-review\", \"personal\", \"app\", \"code-review\"]\nsave = true\n"
    ));
    let warned: Vec<&str> = mixed
        .diagnostics
        .iter()
        .filter(|d| d.path.starts_with("skills"))
        .map(|d| d.path.as_str())
        .collect();
    assert_eq!(warned, ["skills.use[3]"], "a duplicate warns");
    let skills = mixed.preset.unwrap().skills;
    assert_eq!(skills.sources, ["code-review", "personal", "app"]);
    assert!(skills.save);
    let bad = errors(&format!("{head}use = [\"Bundled\", \"a--b\", \" app\"]\n"));
    let paths: Vec<&str> = bad.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(paths, ["skills.use[0]", "skills.use[1]", "skills.use[2]"]);
    assert_eq!(errors(&format!("{head}list = []\n")).len(), 1);
}

#[test]
fn the_skills_section_id_is_the_harness_s() {
    let got = errors("id = \"x\"\nversion = 1\n[[prompt]]\nid = \"skills\"\ntext = \"Mine\"\n");
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].0, "prompt[0].id");
}

#[test]
fn wrap_up_key_parses_and_defaults_off() {
    let with = |limits: &str| {
        let text = format!(
            "id = \"a\"\nversion = 1\nclass = \"interactive\"\n[[prompt]]\nid = \"p\"\ntext = \"x\"\n{limits}"
        );
        let parsed = parse(&text);
        parsed.preset.ok_or(parsed.diagnostics)
    };
    assert!(!with("").unwrap().wrap_up);
    assert!(!with("[limits]\nsteps = 3").unwrap().wrap_up);
    assert!(with("[limits]\nsteps = 3\nwrap_up = true").unwrap().wrap_up);
    assert!(with("[limits]\nwrap_up = \"yes\"").is_err());
    // No built-in asks for it.
    let on = |(_, p): &(_, Parsed)| p.preset.as_ref().unwrap().wrap_up;
    assert!(!builtins().iter().any(on));
}

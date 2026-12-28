// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Parsing and validation: every problem becomes a diagnostic with a path.

use crate::file::PresetFile;
use crate::*;
use harness_core::screen::ScreenMode;
use std::collections::BTreeSet;

#[path = "tier.rs"]
mod tier;

pub(crate) struct Check {
    out: Vec<Diagnostic>,
}

impl Check {
    pub(crate) fn error(&mut self, path: &str, message: impl Into<String>) {
        self.out.push(Diagnostic {
            severity: Severity::Error,
            path: path.into(),
            message: message.into(),
        });
    }

    pub(crate) fn warn(&mut self, path: &str, message: impl Into<String>) {
        self.out.push(Diagnostic {
            severity: Severity::Warning,
            path: path.into(),
            message: message.into(),
        });
    }

    pub(crate) fn pick<T: Clone>(
        &mut self,
        path: &str,
        value: &str,
        options: &[(&str, T)],
    ) -> Option<T> {
        if let Some((_, v)) = options.iter().find(|(k, _)| *k == value) {
            return Some(v.clone());
        }
        let names: Vec<&str> = options.iter().map(|(k, _)| *k).collect();
        self.error(
            path,
            format!(
                "unknown value \"{value}\"; expected one of: {}",
                names.join(", ")
            ),
        );
        None
    }

    fn positive(&mut self, path: &str, v: i64) -> u64 {
        if v <= 0 {
            self.error(path, "must be greater than zero");
            0
        } else {
            v as u64
        }
    }

    pub(crate) fn limit(&mut self, path: &str, v: Option<i64>) -> Option<u64> {
        v.map(|v| self.positive(path, v))
    }
}

fn is_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        && s.as_bytes()[0].is_ascii_lowercase()
}

fn line_col(text: &str, offset: usize) -> (usize, usize) {
    let before = &text[..offset.min(text.len())];
    let line = before.matches('\n').count() + 1;
    let col = before.len() - before.rfind('\n').map_or(0, |i| i + 1) + 1;
    (line, col)
}

pub fn parse(text: &str) -> Parsed {
    let file: PresetFile = match toml::from_str(text) {
        Ok(f) => f,
        Err(e) => {
            let path = match e.span() {
                Some(span) => {
                    let (l, c) = line_col(text, span.start);
                    format!("{l}:{c}")
                }
                None => String::new(),
            };
            return Parsed {
                preset: None,
                diagnostics: vec![Diagnostic {
                    severity: Severity::Error,
                    path,
                    message: crate::file::named_keys(text, e.message().trim()),
                }],
            };
        }
    };
    let mut c = Check { out: Vec::new() };
    let preset = build(&mut c, file);
    c.out.sort_by_key(|d| d.severity != Severity::Error);
    let failed = c.out.iter().any(|d| d.severity == Severity::Error);
    Parsed {
        preset: if failed { None } else { Some(preset) },
        diagnostics: c.out,
    }
}

fn build(c: &mut Check, f: PresetFile) -> Preset {
    if !is_name(&f.id) {
        c.error(
            "id",
            "must be 1 to 64 lowercase letters, digits, - or _, starting with a letter",
        );
    }
    if f.version == 0 {
        c.error("version", "must be 1 or more");
    }
    let name = if f.name.trim().is_empty() {
        f.id.clone()
    } else {
        f.name.clone()
    };
    let class = c
        .pick(
            "class",
            if f.class.is_empty() {
                "interactive"
            } else {
                &f.class
            },
            &[
                ("interactive", SessionClass::Interactive),
                ("autonomous", SessionClass::Autonomous),
                ("delegated", SessionClass::Delegated),
            ],
        )
        .unwrap_or(SessionClass::Interactive);

    let mut prompt = Vec::new();
    if !f.persona.prompt.trim().is_empty() {
        prompt.push(PromptSection {
            id: "persona".into(),
            text: f.persona.prompt.clone(),
        });
    }
    let mut ids = BTreeSet::from(["persona".to_string()]);
    for (i, s) in f.prompt.iter().enumerate() {
        let path = format!("prompt[{i}]");
        if !is_name(&s.id) {
            c.error(&format!("{path}.id"), "must be a short lowercase name");
        } else if s.id == harness_core::skills::SKILLS_SECTION {
            let why = "\"skills\" is the skill catalog's section; the harness writes it";
            c.error(&format!("{path}.id"), why);
        } else if !ids.insert(s.id.clone()) {
            c.error(&format!("{path}.id"), format!("\"{}\" is used twice", s.id));
        }
        if s.text.trim().is_empty() {
            c.error(&format!("{path}.text"), "is empty");
        }
        prompt.push(PromptSection {
            id: s.id.clone(),
            text: s.text.clone(),
        });
    }
    if prompt.is_empty() {
        c.warn(
            "prompt",
            "no persona prompt or prompt sections; the system prompt is empty",
        );
    }

    if f.model.id.trim().is_empty() {
        c.error("model.id", "is empty");
    }
    if f.model.max_output_tokens == 0 {
        c.error("model.max_output_tokens", "must be greater than zero");
    }
    let reasoning = c
        .pick(
            "model.reasoning",
            &f.model.reasoning,
            &[
                ("off", Reasoning::Off),
                ("low", Reasoning::Low),
                ("medium", Reasoning::Medium),
                ("high", Reasoning::High),
            ],
        )
        .unwrap_or(Reasoning::Off);
    let model = ModelSettings {
        id: f.model.id.clone(),
        max_output_tokens: f.model.max_output_tokens,
        reasoning,
        title_model: Some(f.model.title_model.clone()).filter(|m| !m.trim().is_empty()),
    };

    let mut seen = BTreeSet::new();
    for (i, t) in f.tools.allow.iter().enumerate() {
        if !is_name(t) {
            c.error(
                &format!("tools.allow[{i}]"),
                format!("\"{t}\" is not a tool name"),
            );
        } else if !seen.insert(t.as_str()) {
            c.warn(
                &format!("tools.allow[{i}]"),
                format!("\"{t}\" is listed twice"),
            );
        }
    }
    let tools = ToolSettings {
        allow: f.tools.allow.clone(),
        client: f.tools.client,
    };
    let display = display_settings(c, &f.display, &class);
    let ask = ask_settings(c, &f.ask, &class);
    let kits = kit_settings(c, &f.kits.kits);
    for (which, list) in [("allow", &f.web.allow), ("deny", &f.web.deny)] {
        if let Err(e) = harness_core::kits::sites::check_sites(list, which) {
            c.error(&format!("web.{which}"), e);
        }
    }
    let web = f.web.clone();
    let skills = skill_settings(c, &f.skills);
    let memory = memory_settings(c, &f.memory);
    let capture = crate::captures::settings(c, &f.capture, &class);
    let delegate = crate::delegate::settings(c, &f.delegate);

    let limits = Limits {
        tokens: c.limit("limits.tokens", f.limits.tokens),
        steps: c.limit("limits.steps", f.limits.steps),
        wall_ms: c.limit("limits.wall_ms", f.limits.wall_ms),
        cost_micros: c.limit("limits.cost_micros", f.limits.cost_micros),
    };

    let autonomy = c
        .pick(
            "policy.autonomy",
            &f.policy.autonomy,
            &[
                ("strict", Autonomy::Strict),
                ("supervised", Autonomy::Supervised),
                ("trusted", Autonomy::Trusted),
            ],
        )
        .unwrap_or_default();
    for (i, t) in f.policy.allow_outward.iter().enumerate() {
        if !f.tools.allow.contains(t) {
            c.error(
                &format!("policy.allow_outward[{i}]"),
                format!("\"{t}\" is not in tools.allow"),
            );
        }
    }
    let depth = f.policy.max_delegation_depth;
    if !(0..=4).contains(&depth) {
        c.error("policy.max_delegation_depth", "must be between 0 and 4");
    }
    let calls = f.policy.max_calls_per_step;
    if !(1..=64).contains(&calls) {
        c.error("policy.max_calls_per_step", "must be between 1 and 64");
    }
    if let Err(e) = harness_policy::deny::validate(&f.policy.deny) {
        c.error("policy.deny", e);
    }
    let policy = PolicySettings {
        policy: Policy {
            autonomy,
            allow_outward: f.policy.allow_outward.clone(),
            undeclared_client_effects: f.policy.undeclared_client_effects,
        },
        approval_timeout_ms: c.positive("policy.approval_timeout_ms", f.policy.approval_timeout_ms),
        client_timeout_ms: c.positive("policy.client_timeout_ms", f.policy.client_timeout_ms),
        hang_ms: c.positive("policy.hang_ms", f.policy.hang_ms),
        max_delegation_depth: depth.clamp(0, 4) as u32,
        max_calls_per_step: calls.clamp(1, 64) as u32,
        deny: f.policy.deny.clone(),
    };

    let location = c
        .pick(
            "context.location",
            &f.context.location,
            &[
                ("opt_in", LocationMode::OptIn),
                ("never", LocationMode::Never),
            ],
        )
        .unwrap_or(LocationMode::Never);
    let context = ContextSettings {
        link: f.context.link,
        date: f.context.date,
        language: f.context.language,
        location,
        instructions: f.context.instructions,
        instruction_names: instruction_names(c, f.context.instruction_names.as_deref()),
        screen: screen_mode(c, &f.context.screen),
    };
    if !context.link && (f.context.date || f.context.language) {
        c.warn("context.link", "is off, so date and language are not added");
    }

    let title = c
        .pick(
            "post_turn.title",
            &f.post_turn.title,
            &[
                ("off", TitleMode::Off),
                ("auto", TitleMode::Auto),
                ("model", TitleMode::Model),
                ("heuristic", TitleMode::Heuristic),
            ],
        )
        .unwrap_or(TitleMode::Off);

    let k = &f.compaction;
    let summaries = c
        .pick(
            "compaction.summaries",
            &k.summaries,
            &[
                ("off", SummaryMode::Off),
                ("profile", SummaryMode::Profile),
                ("on", SummaryMode::On),
            ],
        )
        .unwrap_or(SummaryMode::Off);
    let compaction = CompactionSettings {
        budget_tokens: c.positive("compaction.budget_tokens", k.budget_tokens),
        trim_over_bytes: c.positive("compaction.trim_over_bytes", k.trim_over_bytes),
        head_bytes: c.positive("compaction.head_bytes", k.head_bytes),
        tail_bytes: c.positive("compaction.tail_bytes", k.tail_bytes),
        summaries,
        keep_turns: k.keep_turns.clamp(0, 1_000) as u32,
    };
    if k.keep_turns < 0 {
        c.error("compaction.keep_turns", "must not be negative");
    }
    if compaction.head_bytes + compaction.tail_bytes >= compaction.trim_over_bytes {
        c.error(
            "compaction",
            "head_bytes plus tail_bytes must be less than trim_over_bytes",
        );
    }

    let mut wake = Vec::new();
    for (i, w) in f.wake.iter().enumerate() {
        let path = format!("wake[{i}]");
        if !matches!(w.on.as_str(), "schedule" | "trigger" | "channel") {
            c.error(
                &format!("{path}.on"),
                format!(
                    "unknown value \"{}\"; expected one of: schedule, trigger, channel",
                    w.on
                ),
            );
        }
        if w.spec.trim().is_empty() {
            c.error(&format!("{path}.spec"), "is empty");
        }
        wake.push(WakeRule {
            on: w.on.clone(),
            spec: w.spec.clone(),
        });
    }
    if !wake.is_empty() && class != SessionClass::Autonomous {
        c.error("wake", "wake-up rules apply only to autonomous sessions");
    }
    if wake.is_empty() && class == SessionClass::Autonomous {
        c.warn(
            "wake",
            "an autonomous session with no wake-up rules never wakes",
        );
    }

    Preset {
        reference: PresetRef {
            id: PresetId::from(f.id.as_str()),
            version: f.version,
        },
        name,
        class,
        persona: Some(f.persona.name.clone()).filter(|n| !n.trim().is_empty()),
        prompt,
        model,
        tools,
        display,
        ask,
        kits,
        web,
        skills,
        memory,
        capture,
        limits,
        wrap_up: f.limits.wrap_up,
        policy,
        context,
        title,
        compaction,
        wake,
        delegate,
    }
}

/// The kits a preset names: each one of `harness_core::offer::KITS`; a
/// duplicate warns and is kept once.
fn kit_settings(c: &mut Check, kits: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, k) in kits.iter().enumerate() {
        let path = format!("kits.use[{i}]");
        if !harness_core::offer::KITS.contains(&k.as_str()) {
            c.error(&path, format!("\"{k}\" is not a tool kit"));
        } else if out.contains(k) {
            c.warn(&path, format!("\"{k}\" is listed twice"));
        } else {
            out.push(k.clone());
        }
    }
    out
}

/// The skills a preset offers (`docs/skills.md`): each entry a root
/// (`bundled`, `app`, `personal`) or a skill's name; a duplicate warns and
/// is kept once.
fn skill_settings(c: &mut Check, f: &crate::file::SkillsFile) -> crate::SkillSettings {
    let mut sources: Vec<String> = Vec::new();
    for (i, s) in f.sources.iter().enumerate() {
        let path = format!("skills.use[{i}]");
        if !harness_core::skills::name_problems(s).is_empty() || s.trim() != s {
            c.error(
                &path,
                format!("\"{s}\" is not a skill root or a skill name"),
            );
        } else if sources.contains(s) {
            c.warn(&path, format!("\"{s}\" is listed twice"));
        } else {
            sources.push(s.clone());
        }
    }
    crate::SkillSettings {
        sources,
        save: f.save,
    }
}

/// Memory (`docs/presets.md`): off unless enabled; every memory tool
/// unless `tools` names some; a name that is not one is an error.
fn memory_settings(c: &mut Check, f: &crate::file::MemoryFile) -> crate::MemorySettings {
    use harness_policy::memory::TOOLS;
    let named = f.tools.clone();
    let mut tools: Vec<String> = Vec::new();
    for (i, t) in named.iter().flatten().enumerate() {
        let path = format!("memory.tools[{i}]");
        if !TOOLS.contains(&t.as_str()) {
            c.error(&path, format!("\"{t}\" is not a memory tool"));
        } else if tools.contains(t) {
            c.warn(&path, format!("\"{t}\" is listed twice"));
        } else {
            tools.push(t.clone());
        }
    }
    if named.is_none() {
        tools = TOOLS.iter().map(|t| t.to_string()).collect();
    }
    if !f.enabled {
        tools.clear();
    }
    crate::MemorySettings {
        enabled: f.enabled,
        tools,
    }
}

/// At most this many display tools in an interactive preset.
pub(crate) const MAX_DISPLAY_TOOLS: usize = 5;

fn display_settings(
    c: &mut Check,
    f: &crate::file::DisplayFile,
    class: &SessionClass,
) -> crate::DisplaySettings {
    let mut seen = BTreeSet::new();
    for (i, t) in f.tools.iter().enumerate() {
        let path = format!("display.tools[{i}]");
        if harness_core::display::display_spec(t).is_none() {
            c.error(&path, format!("\"{t}\" is not a display widget"));
        } else if !seen.insert(t.as_str()) {
            c.warn(&path, format!("\"{t}\" is listed twice"));
        }
    }
    if *class == SessionClass::Interactive && f.tools.len() > MAX_DISPLAY_TOOLS {
        c.error(
            "display.tools",
            format!("an interactive preset offers at most {MAX_DISPLAY_TOOLS} display tools"),
        );
    }
    let mut tools = Vec::new();
    for t in &f.tools {
        if harness_core::display::display_spec(t).is_some() && !tools.contains(t) {
            tools.push(t.clone());
        }
    }
    tier::core_only(c, "display", &f.tools);
    crate::DisplaySettings {
        found: tier::found(c, "display", &f.found),
        max_per_turn: tier::per_turn(c, "display", f.max_per_turn),
        tools,
        enabled: f.enabled,
    }
}

/// At most this many ask tools in an interactive preset.
pub(crate) const MAX_ASK_TOOLS: usize = harness_core::components::MAX_ASKS;

fn ask_settings(
    c: &mut Check,
    f: &crate::file::AskFile,
    class: &SessionClass,
) -> crate::AskSettings {
    let mut tools: Vec<String> = Vec::new();
    for (i, t) in f.tools.iter().enumerate() {
        let path = format!("ask.tools[{i}]");
        if harness_core::ask::ask_spec(t).is_none() {
            c.error(&path, format!("\"{t}\" is not an ask widget"));
        } else if tools.contains(t) {
            c.warn(&path, format!("\"{t}\" is listed twice"));
        } else {
            tools.push(t.clone());
        }
    }
    if *class == SessionClass::Interactive && f.tools.len() > MAX_ASK_TOOLS {
        c.error(
            "ask.tools",
            format!("an interactive preset offers at most {MAX_ASK_TOOLS} ask tools"),
        );
    }
    tier::core_only(c, "ask", &f.tools);
    crate::AskSettings {
        found: tier::found(c, "ask", &f.found),
        max_per_turn: tier::per_turn(c, "ask", f.max_per_turn),
        tools,
        enabled: f.enabled,
    }
}

/// `[context] screen`: `off`, `on_ask` or `watch`.
fn screen_mode(c: &mut Check, value: &str) -> ScreenMode {
    match value {
        "off" => ScreenMode::Off,
        "on_ask" => ScreenMode::OnAsk,
        "watch" => ScreenMode::Watch,
        _ => {
            c.error("context.screen", r#"expected "off", "on_ask" or "watch""#);
            ScreenMode::Off
        }
    }
}

/// `[context] instruction_names`: 1 to 4 names, each 1 to 64 bytes, no
/// `/` or `\\`, not `.` or `..`, unique without case. The default pair
/// when absent; a list that breaks a rule is an error.
fn instruction_names(c: &mut Check, names: Option<&[String]>) -> Vec<String> {
    let Some(names) = names else {
        return crate::INSTRUCTION_NAMES.map(String::from).to_vec();
    };
    let path = "context.instruction_names";
    if names.is_empty() || names.len() > 4 {
        c.error(path, "must list 1 to 4 names");
    }
    let mut seen: Vec<String> = Vec::new();
    for n in names {
        let bad = n.is_empty() || n.len() > 64 || n.contains(['/', '\\']) || n == "." || n == "..";
        if bad {
            c.error(path, format!("\"{n}\" is not a file name"));
        }
        let folded = n.to_lowercase();
        if seen.contains(&folded) {
            c.error(path, format!("\"{n}\" is listed twice"));
        }
        seen.push(folded);
    }
    names.to_vec()
}

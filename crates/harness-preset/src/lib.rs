// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Isonomic Harness presets.
//!
//! A preset is a TOML file that composes a session: persona and prompt
//! sections, the model, tools, limits, policy profile, session class,
//! context settings, post-turn steps, compaction and, for autonomous
//! sessions, wake-up rules. Apps choose settings only through presets.
//!
//! [`parse`] never fails: a preset that does not validate is returned with
//! its [`Diagnostic`]s and no [`Preset`], so the host can keep it listed.

mod builtin;
mod captures;
mod delegate;
mod file;
mod validate;

pub use builtin::{builtin, builtins, BUILTIN_IDS};
pub use delegate::DelegateSettings;
pub use file::WebTable;

use harness_core::*;
use harness_policy::{Autonomy, Limits, Policy};

/// How serious a diagnostic is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    /// The preset cannot be used.
    Error,
    /// The preset works, but probably not as meant.
    Warning,
}

/// One finding about a preset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// Error or warning.
    pub severity: Severity,
    /// Where: a dotted key path such as `policy.autonomy`, or `line:column`
    /// for a TOML syntax error.
    pub path: String,
    /// What is wrong, in plain words.
    pub message: String,
}

/// The result of parsing a preset.
#[derive(Clone, Debug)]
pub struct Parsed {
    /// The preset, when there are no errors.
    pub preset: Option<Preset>,
    /// Everything found, errors first.
    pub diagnostics: Vec<Diagnostic>,
}

impl Parsed {
    /// Whether any diagnostic is an error.
    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error)
    }
}

/// Parse and validate preset TOML.
pub fn parse(text: &str) -> Parsed {
    validate::parse(text)
}

/// The id of the prompt section that is included only while the session
/// offers tools.
pub const TOOLS_SECTION: &str = "tools";

/// A named section of the system prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptSection {
    /// Its id, unique in the preset.
    pub id: String,
    /// Its text.
    pub text: String,
}

/// The model settings.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelSettings {
    /// The model id for replies.
    pub id: String,
    /// The output limit.
    pub max_output_tokens: u32,
    /// The reasoning level.
    pub reasoning: Reasoning,
    /// The small model for the title step on slow profiles, if any.
    pub title_model: Option<String>,
}

impl ModelSettings {
    /// Request parameters for reply steps.
    pub fn params(&self) -> Params {
        Params {
            max_output_tokens: self.max_output_tokens,
            reasoning: self.reasoning.clone(),
            options: Default::default(),
        }
    }
}

/// Which display widgets the preset offers (`docs/display.md`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DisplaySettings {
    /// Display tool names, each a known display spec, in order.
    pub tools: Vec<String>,
    /// A switch for the whole set: `false` offers none.
    pub enabled: bool,
    /// `[display] found`: widgets of the widget tier, offered one at a
    /// time once the model asks for one with `find_widget`, in order.
    pub found: Vec<String>,
    /// `[display] max_per_turn`: fewer shows a turn than the harness's 3.
    pub max_per_turn: Option<usize>,
}

/// Which ask widgets the preset allows (`docs/ask.md`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AskSettings {
    /// Ask tool names the session may register, each a known ask spec, in
    /// order.
    pub tools: Vec<String>,
    /// A switch for the whole set: `false` offers none, whatever the app
    /// registers.
    pub enabled: bool,
    /// `[ask] found`: asks of the widget tier the session may register,
    /// offered one at a time once the model asks for one, in order.
    pub found: Vec<String>,
    /// `[ask] max_per_turn`: fewer asks a turn than the harness's 2.
    pub max_per_turn: Option<usize>,
}

/// Which tools the preset offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolSettings {
    /// Engine and toolkit tools, by name.
    pub allow: Vec<String>,
    /// Whether the owning app's client tools are offered.
    pub client: bool,
}

/// Which skills the preset offers (`docs/skills.md`). Nothing by default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SkillSettings {
    /// `[skills] use`: roots (`bundled`, `app`, `personal`) and skill
    /// names. Named skills come first in the catalog, in this order.
    pub sources: Vec<String>,
    /// `[skills] save`: whether the session may propose a skill to save.
    pub save: bool,
}

/// Memory across sessions: off by default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemorySettings {
    /// `[memory] enabled`: whether the preset's sessions use memory, where
    /// the app holds the grant and the person has memory on.
    pub enabled: bool,
    /// `[memory] tools`: the memory tools offered, in order; every one of
    /// them by default. Empty when memory is off.
    pub tools: Vec<String>,
}

/// What the preset's sessions may record (`docs/captures.md`): nothing by
/// default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureSettings {
    /// `[capture] kinds`: `dictation`, `voice_input`, `meeting`,
    /// `screen_watch`.
    pub kinds: Vec<harness_core::capture::CaptureKind>,
    /// `[capture] roles`: the speech models to use, best first; the first
    /// one the machine has is taken.
    pub roles: Vec<String>,
    /// `[capture] max_ms`: a shorter longest time than the kind's own
    /// (`harness_policy::capture::longest`).
    pub max_ms: Option<u64>,
    /// `[capture] screen_watch_max`: the longest screen watch, in seconds,
    /// from 60 to [`SCREEN_WATCH_MAX_S`].
    pub screen_watch_max: u32,
    /// `[capture] partials`: ask for live partial text where allowed.
    pub partials: bool,
    /// `[capture] avoid_bluetooth_input`: a meeting prefers a wired
    /// microphone.
    pub avoid_bluetooth_input: bool,
    /// `[capture] echo_cancel`: echo handling when a capture asks none;
    /// `None` for the kind's own.
    pub echo_cancel: Option<harness_core::capture::EchoCancel>,
    /// `[capture] vad_start`: speech starts at this probability, percent.
    pub vad_start: u8,
    /// `[capture] vad_end`: silence is under this probability, percent.
    pub vad_end: u8,
}

impl Default for CaptureSettings {
    fn default() -> Self {
        CaptureSettings {
            kinds: Vec::new(),
            roles: Vec::new(),
            max_ms: None,
            screen_watch_max: SCREEN_WATCH_MAX_S,
            partials: true,
            avoid_bluetooth_input: true,
            echo_cancel: None,
            vad_start: 50,
            vad_end: 35,
        }
    }
}

/// The longest screen watch, in seconds: twelve hours.
pub const SCREEN_WATCH_MAX_S: u32 = 43_200;

/// The policy profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicySettings {
    /// Autonomy and pre-approved outward tools.
    pub policy: Policy,
    /// How long an approval waits before it is a denial.
    pub approval_timeout_ms: u64,
    /// How long a client tool waits for its app.
    pub client_timeout_ms: u64,
    /// A step running longer than this is a hang; the watchdog seals it.
    pub hang_ms: u64,
    /// How deep delegation may go.
    pub max_delegation_depth: u32,
    /// The most tool calls of one step that run; the rest are refused.
    pub max_calls_per_step: u32,
    /// The app's deny rules (`[policy] deny`), read after the host's and
    /// before the person's.
    pub deny: Vec<harness_core::access::DenyRule>,
}

/// When the context link adds a location.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocationMode {
    /// Only when the person opted in.
    OptIn,
    /// Never.
    Never,
}

/// The context link's settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextSettings {
    /// Whether the context link runs at all.
    pub link: bool,
    /// Add the date and time zone.
    pub date: bool,
    /// Add the language.
    pub language: bool,
    /// Location.
    pub location: LocationMode,
    /// Place the linked folders' instruction files (MEM-24).
    pub instructions: bool,
    /// The names an instruction file may have, in order of preference.
    pub instruction_names: Vec<String>,
    /// When the screen goes in the context. Key `[context] screen`.
    pub screen: harness_core::screen::ScreenMode,
}

/// The instruction file names when a preset names none.
pub const INSTRUCTION_NAMES: [&str; 2] = ["AGENTS.override.md", "AGENTS.md"];

/// How the title step runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleMode {
    /// No title step.
    Off,
    /// Chosen by hardware profile.
    Auto,
    /// Always a model request.
    Model,
    /// Always the opening words of the first prompt.
    Heuristic,
}

/// The path the title step takes for one session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TitlePath {
    /// No title step.
    Off,
    /// A short model request to this model.
    Model(String),
    /// The opening words of the first prompt, with no request.
    Heuristic,
}

/// When older turns may be summarized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SummaryMode {
    /// Never; trimming only.
    Off,
    /// When the hardware profile allows it (not on Intel).
    Profile,
    /// Always allowed.
    On,
}

/// Compaction settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompactionSettings {
    /// Compact when a request's estimate exceeds this.
    pub budget_tokens: u64,
    /// Tool results longer than this are trimmed first.
    pub trim_over_bytes: u64,
    /// Bytes kept from a trimmed result's start.
    pub head_bytes: u64,
    /// Bytes kept from its end.
    pub tail_bytes: u64,
    /// When summaries are allowed.
    pub summaries: SummaryMode,
    /// Recent turns never summarized.
    pub keep_turns: u32,
}

impl CompactionSettings {
    /// Whether summaries are allowed on this profile.
    pub fn summaries_allowed(&self, profile: Option<&Profile>) -> bool {
        match self.summaries {
            SummaryMode::Off => false,
            SummaryMode::On => true,
            SummaryMode::Profile => !matches!(profile, Some(Profile::Intel)),
        }
    }
}

/// What wakes an autonomous session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WakeRule {
    /// `schedule`, `trigger` or `channel`.
    pub on: String,
    /// The schedule, trigger or channel, as the engine reads it.
    pub spec: String,
}

/// A validated preset.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    /// Its id and version.
    pub reference: PresetRef,
    /// Its display name.
    pub name: String,
    /// The session class it creates.
    pub class: SessionClass,
    /// The persona's name, if any.
    pub persona: Option<String>,
    /// Prompt sections in order; the persona's prompt comes first.
    pub prompt: Vec<PromptSection>,
    /// The model.
    pub model: ModelSettings,
    /// Tools.
    pub tools: ToolSettings,
    /// Display widgets.
    pub display: DisplaySettings,
    /// Ask widgets.
    pub ask: AskSettings,
    /// Tool kit families, in priority order (`docs/kits.md`). Kit tools
    /// are not listed in `tools.allow`.
    pub kits: Vec<String>,
    /// The sites the web and browser kits may and may not go to
    /// (`docs/kits-web.md`, "Site lists").
    pub web: WebTable,
    /// Skills (`docs/skills.md`).
    pub skills: SkillSettings,
    /// Memory (`docs/presets.md`).
    pub memory: MemorySettings,
    /// Captures (`docs/captures.md`).
    pub capture: CaptureSettings,
    /// Budget limits.
    pub limits: Limits,
    /// Run one last reply that calls no tool when the step limit ends a
    /// turn whose last reply asked for tools (`limits.wrap_up`).
    pub wrap_up: bool,
    /// The policy profile.
    pub policy: PolicySettings,
    /// The context link.
    pub context: ContextSettings,
    /// The title step.
    pub title: TitleMode,
    /// Compaction.
    pub compaction: CompactionSettings,
    /// Wake-up rules (autonomous sessions only).
    pub wake: Vec<WakeRule>,
    /// Helpers (`[delegate]`).
    pub delegate: DelegateSettings,
}

impl Preset {
    /// The display tools a session offers the model: the preset's
    /// `[display] tools`, when `enabled` and the model is capable on this
    /// hardware profile (`harness_core::display::display_capable`); none
    /// otherwise.
    pub fn display_tools(&self, profile: Option<&Profile>, model: &str) -> Vec<ToolSpec> {
        if !self.display.enabled || !display::display_capable(profile, model) {
            return Vec::new();
        }
        let specs = self.display.tools.iter();
        specs
            .filter_map(|t| display::display_tool_spec(t))
            .collect()
    }

    /// The ask tools a session keeps of those its app registers, by name:
    /// the preset's `[ask] tools`, when `enabled` and the model is capable
    /// on this hardware profile (the gate display tools use,
    /// `harness_core::display::display_capable`); none otherwise.
    /// `ask_user` is not one of them: it is an engine tool in `[tools]`.
    pub fn ask_tools(&self, profile: Option<&Profile>, model: &str) -> Vec<String> {
        if !self.ask.enabled || !display::display_capable(profile, model) {
            return Vec::new();
        }
        self.ask.tools.clone()
    }

    /// Every prompt section, in order, separated by a blank line: the
    /// system prompt of a session that offers tools.
    pub fn system_prompt(&self) -> String {
        self.system_prompt_for(true)
    }

    /// The composed system prompt, the exact text of `system(preset)`. The
    /// section with the id [`TOOLS_SECTION`] is left out when the session
    /// offers no tools: talk of tools and approvals is noise there, and it
    /// makes small models hedge.
    pub fn system_prompt_for(&self, tools: bool) -> String {
        self.system_prompt_with(tools, None)
    }

    /// [`system_prompt_for`](Self::system_prompt_for), with `tail` as the
    /// last line of the tools section (its own paragraph when the preset
    /// has none). No tools, no tail.
    pub fn system_prompt_with(&self, tools: bool, tail: Option<&str>) -> String {
        let tail = tail.filter(|_| tools);
        let mut parts: Vec<String> = Vec::new();
        let mut placed = false;
        for s in self
            .prompt
            .iter()
            .filter(|s| tools || s.id != TOOLS_SECTION)
        {
            let mut text = s.text.trim_end().to_string();
            if let (true, Some(t)) = (s.id == TOOLS_SECTION, tail) {
                text.push('\n');
                text.push_str(t);
                placed = true;
            }
            parts.push(text);
        }
        if let (false, Some(t)) = (placed, tail) {
            parts.push(t.to_string());
        }
        parts.join("\n\n")
    }

    /// The title step's path on a hardware profile. With `auto`: on Intel
    /// the heuristic (about 3 tokens a second makes even a short request
    /// slow); on Low the small title model when the preset names one, else
    /// the heuristic; elsewhere the reply model.
    pub fn title_path(&self, profile: Option<&Profile>) -> TitlePath {
        let slow = matches!(profile, Some(Profile::Low));
        match self.title {
            TitleMode::Auto if matches!(profile, Some(Profile::Intel)) => TitlePath::Heuristic,
            TitleMode::Off => TitlePath::Off,
            TitleMode::Heuristic => TitlePath::Heuristic,
            TitleMode::Model => TitlePath::Model(
                self.model
                    .title_model
                    .clone()
                    .unwrap_or_else(|| self.model.id.clone()),
            ),
            TitleMode::Auto if slow => match &self.model.title_model {
                Some(m) => TitlePath::Model(m.clone()),
                None => TitlePath::Heuristic,
            },
            TitleMode::Auto => TitlePath::Model(self.model.id.clone()),
        }
    }

    /// Check an app's preset against the host's ceiling: limits and
    /// autonomy may only be tightened, and outward tools are pre-approved
    /// (`allow_outward`) only under a ceiling of `trusted`.
    pub fn check_ceiling(&self, ceiling: &Ceiling) -> Vec<Diagnostic> {
        let mut out = Vec::new();
        let pairs = [
            ("limits.tokens", self.limits.tokens, ceiling.limits.tokens),
            ("limits.steps", self.limits.steps, ceiling.limits.steps),
            (
                "limits.wall_ms",
                self.limits.wall_ms,
                ceiling.limits.wall_ms,
            ),
            (
                "limits.cost_micros",
                self.limits.cost_micros,
                ceiling.limits.cost_micros,
            ),
        ];
        for (path, mine, max) in pairs {
            if let Some(max) = max {
                if mine.is_none_or(|m| m > max) {
                    out.push(Diagnostic {
                        severity: Severity::Error,
                        path: path.into(),
                        message: format!("may only tighten the host default of {max}"),
                    });
                }
            }
        }
        if rank(self.policy.policy.autonomy) > rank(ceiling.autonomy) {
            out.push(Diagnostic {
                severity: Severity::Error,
                path: "policy.autonomy".into(),
                message: "may only tighten the host's autonomy level".into(),
            });
        }
        // Pre-approving an outward tool is running it as `trusted` does.
        if !self.policy.policy.allow_outward.is_empty() && ceiling.autonomy != Autonomy::Trusted {
            out.push(Diagnostic {
                severity: Severity::Error,
                path: "policy.allow_outward".into(),
                message: "outward tools may be pre-approved only where the host allows trusted"
                    .into(),
            });
        }
        out
    }

    /// This preset with its limits tightened to `ceiling` where it sets none
    /// or more.
    pub fn effective_limits(&self, ceiling: &Limits) -> Limits {
        self.limits.tighten(ceiling)
    }
}

/// The most an app's preset may allow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ceiling {
    /// Host default limits.
    pub limits: Limits,
    /// The highest autonomy level.
    pub autonomy: Autonomy,
}

fn rank(a: Autonomy) -> u8 {
    match a {
        Autonomy::Strict => 0,
        Autonomy::Supervised => 1,
        Autonomy::Trusted => 2,
    }
}

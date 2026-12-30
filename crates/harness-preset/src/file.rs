// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The TOML file as written. Every section is optional and has defaults;
//! unknown keys are errors. Values are checked in `validate`.

use serde::Deserialize;

/// A preset file.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PresetFile {
    pub id: String,
    pub version: u32,
    pub name: String,
    pub class: String,
    pub persona: PersonaFile,
    pub prompt: Vec<SectionFile>,
    pub model: ModelFile,
    pub tools: ToolsFile,
    pub display: DisplayFile,
    pub ask: AskFile,
    pub kits: KitsFile,
    pub web: WebTable,
    pub skills: SkillsFile,
    pub memory: MemoryFile,
    pub capture: CaptureFile,
    pub limits: LimitsFile,
    pub policy: PolicyFile,
    pub context: ContextFile,
    pub post_turn: PostTurnFile,
    pub compaction: CompactionFile,
    pub wake: Vec<WakeFile>,
    pub delegate: crate::delegate::DelegateFile,
}

/// `[persona]`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PersonaFile {
    pub name: String,
    pub prompt: String,
}

/// `[[prompt]]`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SectionFile {
    pub id: String,
    pub text: String,
}

/// `[model]`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ModelFile {
    pub id: String,
    pub max_output_tokens: u32,
    pub reasoning: String,
    pub title_model: String,
}

impl Default for ModelFile {
    fn default() -> Self {
        Self {
            id: "local:default".into(),
            max_output_tokens: 4096,
            reasoning: "off".into(),
            title_model: String::new(),
        }
    }
}

/// `[tools]`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ToolsFile {
    pub allow: Vec<String>,
    pub client: bool,
}

impl Default for ToolsFile {
    fn default() -> Self {
        Self {
            allow: Vec::new(),
            client: true,
        }
    }
}

/// `[kits]`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct KitsFile {
    #[serde(rename = "use")]
    pub kits: Vec<String>,
}

/// `[web]`: the sites the web and browser kits may and may not go to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct WebTable {
    /// Hosts the kits may go to; empty means any public host.
    pub allow: Vec<String>,
    /// Hosts the kits never go to.
    pub deny: Vec<String>,
}

/// `[skills]`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SkillsFile {
    #[serde(rename = "use")]
    pub sources: Vec<String>,
    pub save: bool,
}

/// `[memory]`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct MemoryFile {
    pub enabled: bool,
    pub tools: Option<Vec<String>>,
}

/// `[capture]`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CaptureFile {
    pub kinds: Vec<String>,
    pub roles: Option<Vec<String>>,
    pub max_ms: Option<i64>,
    pub screen_watch_max: Option<i64>,
    pub partials: Option<bool>,
    pub avoid_bluetooth_input: Option<bool>,
    pub echo_cancel: Option<String>,
    pub vad_start: Option<i64>,
    pub vad_end: Option<i64>,
    pub target: Option<String>,
    pub deliver: Option<String>,
    pub spoken: Option<String>,
    pub polish: Option<String>,
    pub redeliver_ms: Option<i64>,
}

/// `[display]`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct DisplayFile {
    pub tools: Vec<String>,
    pub enabled: bool,
    pub found: Vec<String>,
    pub max_per_turn: Option<u32>,
}

impl Default for DisplayFile {
    fn default() -> Self {
        Self {
            tools: Vec::new(),
            enabled: true,
            found: Vec::new(),
            max_per_turn: None,
        }
    }
}

/// `[ask]`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct AskFile {
    pub tools: Vec<String>,
    pub enabled: bool,
    pub found: Vec<String>,
    pub max_per_turn: Option<u32>,
}

impl Default for AskFile {
    fn default() -> Self {
        Self {
            tools: Vec::new(),
            enabled: true,
            found: Vec::new(),
            max_per_turn: None,
        }
    }
}

/// `[limits]`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct LimitsFile {
    pub tokens: Option<i64>,
    pub steps: Option<i64>,
    pub wall_ms: Option<i64>,
    pub cost_micros: Option<i64>,
    pub wrap_up: bool,
}

/// `[policy]`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PolicyFile {
    pub autonomy: String,
    pub allow_outward: Vec<String>,
    pub approval_timeout_ms: i64,
    pub client_timeout_ms: i64,
    pub hang_ms: i64,
    pub max_delegation_depth: i64,
    pub max_calls_per_step: i64,
    pub undeclared_client_effects: bool,
    pub deny: Vec<harness_core::access::DenyRule>,
}

impl Default for PolicyFile {
    fn default() -> Self {
        Self {
            autonomy: "supervised".into(),
            allow_outward: Vec::new(),
            approval_timeout_ms: 600_000,
            client_timeout_ms: 60_000,
            hang_ms: 300_000,
            max_delegation_depth: 1,
            max_calls_per_step: 8,
            undeclared_client_effects: false,
            deny: Vec::new(),
        }
    }
}

/// `[context]`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ContextFile {
    pub link: bool,
    pub date: bool,
    pub language: bool,
    pub location: String,
    pub instructions: bool,
    pub instruction_names: Option<Vec<String>>,
    pub screen: String,
}

impl Default for ContextFile {
    fn default() -> Self {
        Self {
            link: true,
            date: true,
            language: true,
            location: "opt_in".into(),
            instructions: false,
            instruction_names: None,
            screen: "off".into(),
        }
    }
}

/// `[post_turn]`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PostTurnFile {
    pub title: String,
}

impl Default for PostTurnFile {
    fn default() -> Self {
        Self {
            title: "auto".into(),
        }
    }
}

/// `[compaction]`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CompactionFile {
    pub budget_tokens: i64,
    pub trim_over_bytes: i64,
    pub head_bytes: i64,
    pub tail_bytes: i64,
    pub summaries: String,
    pub keep_turns: i64,
}

impl Default for CompactionFile {
    fn default() -> Self {
        Self {
            budget_tokens: 24_000,
            trim_over_bytes: 8_192,
            head_bytes: 2_048,
            tail_bytes: 1_024,
            summaries: "profile".into(),
            keep_turns: 4,
        }
    }
}

/// `[[wake]]`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct WakeFile {
    pub on: String,
    pub spec: String,
}

/// An unknown table's error names the keys it holds, as dotted paths, so
/// the person sees `senses.stealth` and not only `senses`.
pub(crate) fn named_keys(text: &str, message: &str) -> String {
    let name = message
        .strip_prefix("unknown field `")
        .and_then(|m| m.split('`').next());
    let table = name.and_then(|n| {
        let doc: toml::Table = toml::from_str(text).ok()?;
        Some((n, doc.get(n)?.as_table()?.clone()))
    });
    match table {
        Some((n, t)) if !t.is_empty() => {
            let keys: Vec<String> = t.keys().map(|k| format!("{n}.{k}")).collect();
            format!("{message}; it holds {}", keys.join(", "))
        }
        _ => message.to_owned(),
    }
}

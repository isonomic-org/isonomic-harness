// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Isonomic Skills in the core (`docs/skills.md`): the specs of the skill
//! tools, beside the kit specs, and the skill format's name rule, which
//! presets and the loader share. A skill is data and never authority; the
//! loader, the catalog and the tools live in harness-skills.

use crate::kinds::{Concurrency, Effect, ScopeKind, ToolKind};
use crate::kits::KitField;
use crate::payload::ToolSpec;
use crate::value::Value;

/// The id of the prompt section that holds the skill catalog. It is part of
/// the system prompt only while the session offers skills, and a preset may
/// not use the id for a section of its own.
pub const SKILLS_SECTION: &str = "skills";

/// The longest skill name, in characters.
pub const MAX_NAME_CHARS: usize = 64;

/// A skill tool as specified. The two that read have no effect and no
/// scope and are offered whenever the session has a skill catalog;
/// `skill_save` changes the person's data on the scope `skills` and is
/// offered when the preset allows it. All sit outside the kit tool budget.
#[derive(Clone, Debug)]
pub struct SkillToolSpec {
    /// The name the model calls.
    pub name: &'static str,
    /// One line, at most 140 characters.
    pub description: &'static str,
    /// At most four flat fields.
    pub fields: &'static [KitField],
    /// What a call can do; empty for the tools that read.
    pub effects: &'static [Effect],
    /// The kind of thing a call touches; `None` for the tools that read.
    pub scope: Option<ScopeKind>,
    /// The schema revision that added it.
    pub since_revision: u32,
}

impl SkillToolSpec {
    /// The spec as offered to the model.
    pub fn tool_spec(&self) -> ToolSpec {
        let props = self.fields.iter().map(|f| {
            let field = Value::object([
                ("type", Value::from(f.kind)),
                ("description", Value::from(f.description)),
            ]);
            (f.name, field)
        });
        let required: Vec<&str> = self
            .fields
            .iter()
            .filter(|f| f.required)
            .map(|f| f.name)
            .collect();
        ToolSpec {
            name: self.name.into(),
            description: self.description.into(),
            input_schema: Value::object([
                ("type", Value::from("object")),
                ("properties", Value::object(props)),
                ("required", Value::from(required)),
            ]),
            kind: ToolKind::Engine,
            effects: self.effects.to_vec(),
            concurrency: match self.effects.is_empty() {
                true => Concurrency::Parallel,
                false => Concurrency::Serial,
            },
            scope: self.scope.clone(),
        }
    }
}

const fn field(
    name: &'static str,
    kind: &'static str,
    description: &'static str,
    required: bool,
) -> KitField {
    KitField {
        name,
        kind,
        description,
        required,
    }
}

/// `skill_view`: the instructions of a skill, or one of its files.
pub const SKILL_VIEW: &str = "skill_view";
/// `skill_search`: skills the catalog had no room for.
pub const SKILL_SEARCH: &str = "skill_search";
/// `skill_save`: propose a new personal skill. It always asks, and the
/// skill stays off until the person approves it in their skills list.
pub const SKILL_SAVE: &str = "skill_save";

/// The id of the scope a `skill_save` call touches: the person's own
/// skills. No grant covers it, so every call asks.
pub const SKILLS_SCOPE_ID: &str = "personal";

/// The skill tools, in a fixed order.
pub const SKILL_SPECS: &[SkillToolSpec] = &[
    SkillToolSpec {
        name: SKILL_VIEW,
        description:
            "Load a skill's instructions, or one of its reference or asset files, a part at a time.",
        fields: &[
            field(
                "name",
                "string",
                "The skill's name, from the skills list",
                true,
            ),
            field(
                "file",
                "string",
                "A file of the skill, like references/forms.md",
                false,
            ),
            field("part", "integer", "Which part to show, from 1", false),
        ],
        effects: &[],
        scope: None,
        since_revision: 1,
    },
    SkillToolSpec {
        name: SKILL_SEARCH,
        description: "Find skills by what they are for: up to five, each with its summary.",
        fields: &[field(
            "query",
            "string",
            "Words that describe the task",
            true,
        )],
        effects: &[],
        scope: None,
        since_revision: 1,
    },
    SkillToolSpec {
        name: SKILL_SAVE,
        description:
            "Propose a new skill from what you learned. The person is asked, and it stays off until they approve it.",
        fields: &[
            field(
                "name",
                "string",
                "A new name: lowercase letters, digits and hyphens, like fix-tests",
                true,
            ),
            field(
                "description",
                "string",
                "One or two sentences: what the skill does and when to use it",
                true,
            ),
            field(
                "text",
                "string",
                "The skill's instructions, whole",
                true,
            ),
        ],
        effects: &[Effect::ModifiesData],
        scope: Some(ScopeKind::Skills),
        since_revision: 1,
    },
];

/// A skill tool's spec by name.
pub fn skill_tool_spec(name: &str) -> Option<&'static SkillToolSpec> {
    SKILL_SPECS.iter().find(|s| s.name == name)
}

/// Whether `name` is a skill tool. Skill tools are offered with a skill
/// catalog, or by the preset's `[skills] save`, never by being named in a
/// preset's `tools.allow`.
pub fn is_skill_tool(name: &str) -> bool {
    skill_tool_spec(name).is_some()
}

/// The root of the skills the person wrote or imported, as a skill
/// tool's result names it in its `meta`.
pub const PERSONAL_ROOT: &str = "personal";

/// Whether the result of a call to `tool`, with this `meta`, brought a
/// personal skill's text into the session: a skill tool's result whose
/// `root` is the personal root, or whose `roots` hold it. That text was
/// written outside Isonomic, so it counts as untrusted content, though
/// the skill tools declare no effect.
pub fn personal_text(tool: &str, meta: Option<&Value>) -> bool {
    let personal = |v: &Value| v.as_str() == Some(PERSONAL_ROOT);
    let Some(meta) = meta.filter(|_| is_skill_tool(tool)) else {
        return false;
    };
    meta.get("root").is_some_and(personal)
        || matches!(meta.get("roots"), Some(Value::Array(all)) if all.iter().any(personal))
}

/// One way a skill name breaks the format's rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameProblem {
    /// Empty, or only spaces.
    Empty,
    /// Over [`MAX_NAME_CHARS`] characters.
    TooLong,
    /// It has an uppercase letter.
    NotLowercase,
    /// It starts or ends with a hyphen.
    EdgeHyphen,
    /// It has two hyphens in a row.
    DoubleHyphen,
    /// A character that is not `a` to `z`, a digit or a hyphen.
    BadCharacter,
}

impl NameProblem {
    /// The problem in words.
    pub fn message(self) -> &'static str {
        match self {
            NameProblem::Empty => "the name is empty",
            NameProblem::TooLong => "the name is over 64 characters",
            NameProblem::NotLowercase => "the name must be lowercase",
            NameProblem::EdgeHyphen => "the name cannot start or end with a hyphen",
            NameProblem::DoubleHyphen => "the name cannot have two hyphens in a row",
            NameProblem::BadCharacter => "the name may hold only a to z, digits and hyphens",
        }
    }
}

/// Every way `name` breaks the skill format's name rule; empty when it is
/// a valid name. A name holds only `a` to `z`, `0` to `9` and hyphens, as
/// the format's specification says. A letter or digit of any other script
/// or form is refused, so no two valid names read the same.
pub fn name_problems(name: &str) -> Vec<NameProblem> {
    let name = name.trim();
    if name.is_empty() {
        return vec![NameProblem::Empty];
    }
    let mut out = Vec::new();
    if name.chars().count() > MAX_NAME_CHARS {
        out.push(NameProblem::TooLong);
    }
    if name != name.to_lowercase() {
        out.push(NameProblem::NotLowercase);
    }
    if name.starts_with('-') || name.ends_with('-') {
        out.push(NameProblem::EdgeHyphen);
    }
    if name.contains("--") {
        out.push(NameProblem::DoubleHyphen);
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        out.push(NameProblem::BadCharacter);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::DISPLAY_SPECS;
    use crate::kits::FILES_SPECS;

    #[test]
    fn specs_are_flat_short_and_only_the_save_has_an_effect_and_a_scope() {
        assert_eq!(SKILL_SPECS.len(), 3);
        for s in SKILL_SPECS {
            assert!(s.name.chars().count() <= 24, "{}", s.name);
            assert!(s.fields.len() <= 4, "{}", s.name);
            assert!(s.description.chars().count() <= 140, "{}", s.name);
            for f in s.fields {
                assert!(["string", "integer", "boolean"].contains(&f.kind));
                assert!(f.description.chars().count() <= 80, "{}.{}", s.name, f.name);
            }
            let t = s.tool_spec();
            if s.name == SKILL_SAVE {
                assert_eq!(t.effects, [Effect::ModifiesData]);
                assert_eq!(t.scope, Some(ScopeKind::Skills));
                assert_eq!(t.concurrency, Concurrency::Serial);
                assert!(s.fields.iter().all(|f| f.required && f.kind == "string"));
            } else {
                assert!(t.effects.is_empty() && t.scope.is_none());
            }
            assert_eq!(t.kind, ToolKind::Engine);
            assert!(is_skill_tool(s.name));
        }
        assert!(!is_skill_tool("read_file"));
    }

    #[test]
    fn only_a_skill_tools_result_from_the_personal_root_is_personal_text() {
        let root = |r: &str| Value::object([("root", Value::from(r))]);
        assert!(personal_text(SKILL_VIEW, Some(&root("personal"))));
        assert!(!personal_text(SKILL_VIEW, Some(&root("bundled"))));
        assert!(!personal_text(SKILL_VIEW, None));
        assert!(!personal_text("read_file", Some(&root("personal"))));
        let roots = Value::object([("roots", Value::from(vec!["app", "personal"]))]);
        assert!(personal_text(SKILL_SEARCH, Some(&roots)));
        // A save brings no skill's text in: what it stores is the model's.
        let saved = Value::object([
            ("skill", Value::from("x")),
            ("state", Value::from("proposed")),
        ]);
        assert!(!personal_text(SKILL_SAVE, Some(&saved)));
    }

    #[test]
    fn no_skill_tool_shares_a_name_with_another_spec() {
        for s in SKILL_SPECS {
            assert!(FILES_SPECS.iter().all(|k| k.name != s.name));
            assert!(DISPLAY_SPECS.iter().all(|d| d.name != s.name));
        }
    }

    #[test]
    fn the_name_rule_matches_the_format() {
        for ok in ["pdf-processing", "data-analysis", "code-review", "a", "x9"] {
            assert!(name_problems(ok).is_empty(), "{ok}");
        }
        assert_eq!(name_problems("PDF-Processing"), [NameProblem::NotLowercase]);
        assert_eq!(name_problems("-pdf"), [NameProblem::EdgeHyphen]);
        assert_eq!(name_problems("pdf-"), [NameProblem::EdgeHyphen]);
        assert_eq!(
            name_problems("pdf--processing"),
            [NameProblem::DoubleHyphen]
        );
        assert_eq!(name_problems("my_skill"), [NameProblem::BadCharacter]);
        assert_eq!(name_problems("  "), [NameProblem::Empty]);
        assert_eq!(name_problems(&"a".repeat(65)), [NameProblem::TooLong]);
        assert!(name_problems(&"a".repeat(64)).is_empty());
        // Only a to z and 0 to 9: a letter of another script or form, or
        // one that draws as nothing, is not part of a name.
        for bad in [
            "\u{ff50}\u{ff44}\u{ff46}",
            "pdf\u{3164}",
            "\u{1d429}df",
            "\u{fb01}le",
            "x\u{b2}",
            "p\u{434}f",
            "caf\u{e9}",
            "\u{6280}\u{80fd}",
            "pdf\u{200d}",
        ] {
            assert!(
                name_problems(bad).contains(&NameProblem::BadCharacter),
                "{bad}"
            );
        }
    }
}

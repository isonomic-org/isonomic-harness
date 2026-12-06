// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `skill_save`: the agent writes down what it learned as a new personal
//! skill. A skill is instructions a model will later follow, so three
//! things hold whatever the session, the preset or the grants say:
//!
//! - every call asks the person, the approval shows the name, the
//!   description and the whole text, and the answer is for that call only;
//! - what is saved is a personal skill that is off. It is offered to no
//!   session until the person reads and approves it in their skills list,
//!   which is a separate act from the approval that saved it;
//! - a save adds a skill and nothing else: it never replaces, edits,
//!   enables or removes one.
//!
//! The call's three fields are checked before the person is asked, so no
//! approval is spent on a save that cannot work, and again as the call
//! runs. The behaviour of creating a skill follows R14's skill management
//! tool; the differences are in `docs/kits-deviations-skills.md`.

use crate::header::{self, MAX_DESCRIPTION_CHARS};
use crate::store::{Root, SkillStore};
use crate::tools::{clip, errors, text, Offered};
use harness_core::access::{Access, PreviewItem, Scope};
use harness_core::skills::{name_problems, SKILLS_SCOPE_ID};
use harness_core::{Remember, ScopeKind, Value};
use harness_tools::{ToolCtx, ToolDone};

/// The longest instructions a save takes, in bytes. The person reads all
/// of it before they answer.
pub const MAX_TEXT_BYTES: usize = 16 * 1024;

/// What the person sees the scope called.
pub const SCOPE_LABEL: &str = "Your skills";

/// A refusal: a stable code and a sentence for the model.
pub(crate) type Refusal = (&'static str, String);

/// A skill as a call proposes it, checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    /// The name, which is the folder.
    pub name: String,
    /// The description, on one line.
    pub description: String,
    /// The instructions.
    pub text: String,
}

/// Whether `c` could hide text from the person reading an approval: a
/// control character other than a line break or a tab, or a character
/// that draws as nothing or changes the direction of the text around it.
fn hidden(c: char) -> bool {
    (c.is_control() && c != '\n' && c != '\t')
        || matches!(c,
            '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

fn invalid(message: impl Into<String>) -> Refusal {
    (errors::INVALID, message.into())
}

impl Draft {
    /// The draft a call's input holds, or why it cannot be saved.
    pub fn read(input: &Value) -> Result<Draft, (&'static str, String)> {
        let name = text(input, "name");
        if let Some(p) = name_problems(name).first() {
            let msg = format!("{}. Use a to z, digits and hyphens.", p.message());
            return Err(invalid(msg));
        }
        if Root::parse(name).is_some() {
            return Err(invalid(
                "bundled, app and personal are not skill names. Choose another name.",
            ));
        }
        let description = text(input, "description");
        if description.chars().any(|c| hidden(c) && !c.is_whitespace()) {
            return Err(invalid("description holds characters that do not show."));
        }
        // One line: the catalog and the approval show it as one.
        let words: Vec<&str> = description.split_whitespace().collect();
        let description = words.join(" ");
        if description.is_empty() {
            return Err(invalid(
                "description says what the skill does and when to use it.",
            ));
        }
        if description.chars().count() > MAX_DESCRIPTION_CHARS {
            return Err(invalid("description is over 1024 characters. Shorten it."));
        }
        let body = text(input, "text").replace("\r\n", "\n");
        if body.is_empty() {
            return Err(invalid("text is the skill's instructions."));
        }
        if body.len() > MAX_TEXT_BYTES {
            let msg = format!(
                "text is {} bytes; a saved skill holds at most {MAX_TEXT_BYTES}. Shorten it.",
                body.len()
            );
            return Err(invalid(msg));
        }
        if body.chars().any(hidden) {
            return Err(invalid("text holds characters that do not show."));
        }
        let draft = Draft {
            name: name.to_owned(),
            description,
            text: body,
        };
        // What is stored must read back as what the person was shown.
        let document = draft.document();
        let same = header::read(&document).is_ok_and(|d| {
            d.header.problems(Some(&draft.name)).is_empty()
                && d.header.description.as_deref() == Some(&draft.description)
                && d.body == draft.text
        });
        match same {
            true => Ok(draft),
            false => Err(invalid(
                "The skill cannot be written in the skill format. Use plain text.",
            )),
        }
    }

    /// The draft as a `SKILL.md`: the name and the description as the
    /// header, the text as the instructions. Nothing else is written, so
    /// a saved skill names no kits, no tools and no version.
    pub fn document(&self) -> String {
        format!(
            "---\nname: {}\ndescription: '{}'\n---\n{}\n",
            self.name,
            self.description.replace('\'', "''"),
            self.text
        )
    }

    /// What the approval shows: every value whole.
    pub fn preview(&self) -> Vec<PreviewItem> {
        let item = |label: &str, value: &str| PreviewItem {
            label: label.to_owned(),
            value: value.to_owned(),
        };
        vec![
            item("Name", &self.name),
            item("Description", &self.description),
            item("Instructions", &self.text),
        ]
    }
}

/// The checked draft of a call in a session that may save, when no skill
/// the app can be offered has its name: a save shadows nothing.
async fn draft(
    store: &dyn SkillStore,
    input: &Value,
    cx: &ToolCtx,
    offered: &Offered,
) -> Result<Draft, Refusal> {
    if !offered.save {
        let msg = "This session cannot save skills.";
        return Err((errors::UNAVAILABLE, msg.to_owned()));
    }
    let draft = Draft::read(input)?;
    let taken = offered.skills.iter().any(|s| s.name == draft.name)
        || store
            .enabled(&cx.app)
            .await
            .iter()
            .any(|s| s.at.folder == draft.name);
    if taken {
        let msg = format!(
            "A skill named {} already exists. Choose another name.",
            draft.name
        );
        return Err((errors::EXISTS, msg));
    }
    Ok(draft)
}

/// What a save touches: the person's own skills. It cannot be undone by
/// the engine and may be allowed once only.
pub(crate) async fn access(
    store: &dyn SkillStore,
    input: &Value,
    cx: &ToolCtx,
    offered: &Offered,
) -> Result<Access, Refusal> {
    let draft = draft(store, input, cx, offered).await?;
    Ok(Access {
        scope: Scope {
            kind: ScopeKind::Skills,
            id: SKILLS_SCOPE_ID.to_owned(),
            label: SCOPE_LABEL.to_owned(),
        },
        preview: draft.preview(),
        reversible: false,
        remember: Remember::Once,
        confined: false,
        effects: None,
    })
}

/// Save the call's draft as a personal skill that is off.
pub(crate) async fn save(
    store: &dyn SkillStore,
    input: &Value,
    cx: &ToolCtx,
    offered: &Offered,
) -> Result<ToolDone, Refusal> {
    let draft = draft(store, input, cx, offered).await?;
    let document = draft.document();
    let stored = store.propose(&cx.app, &draft.name, &document, cx.now);
    let hash = stored.await.map_err(|e| (e.code, e.message))?;
    let shown = format!(
        "Proposed. {} is saved as a personal skill that is off. It cannot be loaded until the person approves it in their skills list.",
        draft.name
    );
    let cap = cx.result_cap.unwrap_or(crate::tools::DEFAULT_CAP);
    let mut done = ToolDone::ok(clip(&shown, cap));
    done.meta = Some(Value::object([
        ("skill", Value::from(draft.name.as_str())),
        ("state", Value::from("proposed")),
        ("hash", Value::from(hash.as_str())),
    ]));
    Ok(done)
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Skills in the host (`docs/skills.md`): the catalog a new session is
//! offered, inside the capability table's budget, the two skill tools
//! that come with it, and `skill_save` when the preset allows it. A skill
//! is data: nothing here reads a skill's text into policy, grants, limits
//! or the preset's tools.

use crate::host::{Inner, Slot};
use crate::HostError;
use harness_core::offer::offer;
use harness_core::skills::SKILL_SAVE;
use harness_core::{AppId, Block, SessionClass, SessionId, ToolSpec};
use harness_preset::Preset;
use harness_skills::catalog::Selection;

/// The roots and skills a preset's sessions are offered: its
/// `[skills] use` for an interactive session, and nothing for any other
/// class, as kits are (`docs/kits-deviations-skills.md`, entry 43).
pub(crate) fn sources(preset: &Preset) -> &[String] {
    match preset.class {
        SessionClass::Interactive => &preset.skills.sources,
        _ => &[],
    }
}

/// Whether a preset's sessions may propose a skill with `skill_save`:
/// its `[skills] save`, for an interactive session only.
pub(crate) fn saves(preset: &Preset) -> bool {
    preset.class == SessionClass::Interactive && preset.skills.save
}

impl Inner {
    fn skill_kits(
        &self,
        app: &AppId,
        session: &SessionId,
        class: &SessionClass,
        tools: &[ToolSpec],
    ) -> (Vec<String>, Vec<String>) {
        // The kits the session offers a tool of, and those tools.
        let (mut kits, mut named): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
        for t in &self.engine_tools(app, session, class) {
            let name = t.spec().name;
            let offered = tools.iter().any(|s| s.name == name);
            if let Some(k) = t.kit().filter(|_| offered) {
                named.push(name);
                if !kits.iter().any(|have| have == k.kit) {
                    kits.push(k.kit.to_owned());
                }
            }
        }
        (kits, named)
    }

    /// Validate the complete selection without writing anything. Use
    /// today's admission rules even when the model has no skill catalog.
    pub(crate) async fn message_skills(
        &self,
        slot: &Slot,
        selected: &[String],
    ) -> Result<Vec<Block>, HostError> {
        let mut names = Vec::new();
        for name in selected {
            if !harness_core::skills::name_problems(name).is_empty() {
                return Err(HostError::InvalidInput("Invalid skill name.".into()));
            }
            if !names.contains(name) {
                if names.len() == 2 {
                    return Err(HostError::InvalidInput("Choose at most two skills.".into()));
                }
                names.push(name.clone());
            }
        }
        let unavailable = || HostError::InvalidInput("A selected skill is unavailable.".into());
        let cfg = &slot.cfg;
        let sources = sources(&cfg.preset);
        if sources.is_empty() {
            return Err(unavailable());
        }
        let kit = self.skills().ok_or_else(unavailable)?;
        let current = self.current_offer(slot);
        let (kits, _) = self.skill_kits(&slot.app, &slot.id, &cfg.preset.class, &current.offered);
        let budget = offer(cfg.profile.as_ref(), &cfg.preset.model.id, cfg.calls_tools);
        let selection = Selection {
            sources,
            kits: &kits,
            entries: budget.skill_entries,
            bytes: budget.skill_bytes,
        };
        kit.message(&slot.app, &slot.id, &selection, &names, slot.result_cap)
            .await
            .ok_or_else(unavailable)
    }

    /// `cfg` with the session's skills, when the host has a skill store
    /// and the capability table gives the session's profile and model a
    /// skill budget. A preset that offers skills brings the catalog as the
    /// system prompt's last section, `skill_view`, and `skill_search` when
    /// the catalog leaves skills out. A preset that allows saving brings
    /// `skill_save`, with or without a catalog, when the app may save
    /// (`ScopeResolver::may_save_skills`). Otherwise `cfg` as it is:
    /// no section and no skill tool. Interactive sessions only.
    pub(crate) async fn with_skills(
        &self,
        mut cfg: harness_loop::Config,
        app: &AppId,
        session: &SessionId,
    ) -> harness_loop::Config {
        let Some(kit) = self.skills() else {
            return cfg;
        };
        let sources = sources(&cfg.preset).to_vec();
        let budget = offer(cfg.profile.as_ref(), &cfg.preset.model.id, cfg.calls_tools);
        let save =
            saves(&cfg.preset) && budget.skill_entries > 0 && self.deps.scopes.may_save_skills(app);
        if sources.is_empty() && !save {
            return cfg;
        }
        let (kits, mut named) = self.skill_kits(app, session, &cfg.preset.class, &cfg.tools);
        let selection = Selection {
            sources: &sources,
            kits: &kits,
            entries: budget.skill_entries,
            bytes: budget.skill_bytes,
        };
        let catalog = kit.catalog(app, &selection).await;
        let mut tools = catalog.tools();
        if save {
            tools.push(SKILL_SAVE);
        }
        if tools.is_empty() {
            return cfg;
        }
        named.extend(tools.iter().map(|t| (*t).to_owned()));
        cfg.tools = self
            .registry_for(&cfg.preset, (app, session), &named)
            .specs();
        cfg.offer_display();
        cfg.skills = catalog.text.clone();
        kit.open_with(session, app, &catalog, &kits, save);
        cfg
    }
}

#[cfg(test)]
mod tests {
    use super::{saves, sources};

    #[test]
    fn only_an_interactive_preset_offers_skills() {
        let preset = |class: &str| {
            let text = format!(
                "id = \"p\"\nversion = 1\nclass = \"{class}\"\n[persona]\nprompt = \"Hi.\"\n[skills]\nuse = [\"bundled\"]\n"
            );
            harness_preset::parse(&text).preset.expect("a preset")
        };
        assert_eq!(sources(&preset("interactive")), ["bundled"]);
        assert!(sources(&preset("autonomous")).is_empty());
        assert!(sources(&preset("delegated")).is_empty());
    }

    #[test]
    fn only_an_interactive_preset_that_says_so_saves_skills() {
        let preset = |class: &str, save: &str| {
            let text = format!(
                "id = \"p\"\nversion = 1\nclass = \"{class}\"\n[persona]\nprompt = \"Hi.\"\n[skills]\n{save}"
            );
            harness_preset::parse(&text).preset.expect("a preset")
        };
        assert!(saves(&preset("interactive", "save = true\n")));
        assert!(!saves(&preset("interactive", "save = false\n")));
        assert!(!saves(&preset("interactive", "")));
        assert!(!saves(&preset("autonomous", "save = true\n")));
        assert!(!saves(&preset("delegated", "save = true\n")));
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Skills in the host (`docs/skills.md`): the catalog a new session is
//! offered, inside the capability table's budget, and the two skill tools
//! that come with it. A skill is data: nothing here reads a skill's text
//! into policy, grants, limits or the preset's tools.

use crate::host::Inner;
use harness_core::offer::offer;
use harness_core::{AppId, SessionClass, SessionId};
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

impl Inner {
    /// `cfg` with the session's skill catalog, when the host has a skill
    /// store, the preset offers skills and the capability table gives the
    /// session's profile and model a budget: the catalog as the system
    /// prompt's last section, `skill_view`, and `skill_search` when the
    /// catalog leaves skills out. Otherwise `cfg` as it is: no section and
    /// neither tool. Interactive sessions only.
    pub(crate) async fn with_skills(
        &self,
        mut cfg: harness_loop::Config,
        app: &AppId,
        session: &SessionId,
    ) -> harness_loop::Config {
        let Some(kit) = &self.skills else {
            return cfg;
        };
        let sources = sources(&cfg.preset).to_vec();
        if sources.is_empty() {
            return cfg;
        }
        let budget = offer(cfg.profile.as_ref(), &cfg.preset.model.id, cfg.calls_tools);
        // The kits the session offers a tool of, and those tools.
        let (mut kits, mut named): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
        for t in &self.cfg.tools {
            let name = t.spec().name;
            let offered = cfg.tools.iter().any(|s| s.name == name);
            if let Some(k) = t.kit().filter(|_| offered) {
                named.push(name);
                if !kits.iter().any(|have| have == k.kit) {
                    kits.push(k.kit.to_owned());
                }
            }
        }
        let selection = Selection {
            sources: &sources,
            kits: &kits,
            entries: budget.skill_entries,
            bytes: budget.skill_bytes,
        };
        let catalog = kit.catalog(app, &selection).await;
        let tools = catalog.tools();
        if tools.is_empty() {
            return cfg;
        }
        named.extend(tools.iter().map(|t| (*t).to_owned()));
        cfg.tools = self.registry_for(&cfg.preset, app, &named).specs();
        cfg.offer_display();
        cfg.skills = catalog.text.clone();
        kit.open(session, app, &catalog, &kits);
        cfg
    }
}

#[cfg(test)]
mod tests {
    use super::sources;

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
}

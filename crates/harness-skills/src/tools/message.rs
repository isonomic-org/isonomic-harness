// Copyright 2027 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Explicit, per-message skills. Preparing blocks has no side effects.

use super::{clip, page, SkillKit, DEFAULT_CAP, MIN_CAP};
use crate::catalog::{self, Selection};
use crate::store::{file_ok, Root, SkillAt};
use harness_core::block::SkillBlock;
use harness_core::{AppId, Block, Millis, SessionId};

impl SkillKit {
    /// Resolve the selection together, independently of how many names
    /// fit on the catalog's lines. Apply the same root precedence and kit
    /// checks even when the model cannot call tools.
    pub async fn message(
        &self,
        app: &AppId,
        session: &SessionId,
        selection: &Selection<'_>,
        names: &[String],
        cap: Option<usize>,
    ) -> Option<Vec<Block>> {
        let cap = cap.unwrap_or(DEFAULT_CAP);
        if cap < MIN_CAP || names.len() > 2 {
            return None;
        }
        let offered = self.offered(session);
        let mut enabled = self.store.enabled(app).await;
        enabled.retain(|s| names.contains(&s.at.folder));
        let (skills, _) = catalog::load(&enabled);
        let mut blocks = Vec::new();
        for name in names {
            let skill = skills
                .iter()
                .find(|s| s.name == *name && selection.admits(s))?;
            let stored = enabled.iter().find(|s| s.at == skill.at)?;
            let can_page = offered.as_ref().is_some_and(|o| {
                o.app == *app
                    && o.skills.iter().any(|s| s.at == skill.at)
                    && skill.kits.iter().all(|k| o.kits.contains(k))
            });
            let mut files = self.store.files(app, &skill.at).await.ok()?;
            files.retain(|f| file_ok(f));
            let doc = crate::header::read(&stored.document).ok()?;
            let (text, _, parts) = page(skill, "", doc.body, &files, cap, None, can_page).ok()?;
            blocks.push(Block::Skill(SkillBlock {
                name: skill.name.clone(),
                root: skill.at.root.as_str().to_owned(),
                hash: skill.hash.clone(),
                part: 1,
                parts: parts.try_into().ok()?,
                text: clip(&text, cap),
            }));
        }
        Some(blocks)
    }

    /// Count each explicitly selected skill once when its user event
    /// enters the log. A retry of a refused send starts with a clean slate.
    pub async fn used_in_message(&self, app: &AppId, content: &[Block], now: Millis) {
        for block in content {
            if let Block::Skill(s) = block {
                if let Some(root) = Root::parse(&s.root) {
                    let at = SkillAt {
                        root,
                        folder: s.name.clone(),
                    };
                    self.store.used(app, &at, now).await;
                }
            }
        }
    }
}

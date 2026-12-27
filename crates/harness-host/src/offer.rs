// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A session's offer in the host (`docs/tools.md`): the tools the model
//! is shown, and the ones that passed every filter but did not fit and
//! stay findable. A tool that failed a filter is in neither.

use crate::exec::lock;
use crate::host::{Inner, Slot};
use harness_core::*;
use harness_loop::Input as LoopInput;
use harness_preset::Preset;
use harness_tools::Registry;
use std::sync::Arc;

impl Inner {
    /// The specs of `names` a session of `app` may call, in the order of
    /// `names`: the tools left out of the offer that stay findable.
    pub(crate) fn findable(
        &self,
        preset: &Preset,
        (app, session): (&AppId, &SessionId),
        names: &[String],
    ) -> Vec<ToolSpec> {
        let mut r = self.registry_for(preset, (app, session), names);
        r.place(names);
        r.findable(names)
    }

    /// The registry a session's slot runs with: the engine tools it is
    /// offered by name and the findable ones, marked so. Client tools come
    /// in when the app registers them.
    pub(crate) fn slot_registry(
        &self,
        preset: &Preset,
        ids: (&AppId, &SessionId),
        cfg: &harness_loop::Config,
    ) -> Registry {
        // Every engine tool in the list got there through the offer rule.
        let found: Vec<String> = cfg.findable.iter().map(|t| t.name.clone()).collect();
        let names: Vec<String> = cfg
            .tools
            .iter()
            .map(|t| t.name.clone())
            .chain(found.iter().cloned())
            .collect();
        let mut r = self.registry_for(preset, ids, &names);
        r.place(&found);
        r
    }

    /// Every kit's revision, in the host's kit order.
    pub(crate) fn revisions(&self) -> Vec<u64> {
        self.kits.iter().map(|k| k.revision()).collect()
    }

    /// At a turn boundary: when a kit's revision moved since the session's
    /// offer was made, make it again and hand the loop the new list. The
    /// loop holds a list given during a turn until the turn ends.
    pub(crate) async fn refresh_offer(self: &Arc<Self>, slot: &Arc<Slot>) {
        let now = self.revisions();
        if *lock(&slot.revisions) == now {
            return;
        }
        *lock(&slot.revisions) = now;
        let cfg = &slot.cfg;
        let model = Some(cfg.preset.model.id.as_str());
        let got = self.kit_tools(
            &cfg.preset,
            &slot.app,
            &slot.id,
            cfg.profile.as_ref(),
            model,
        );
        let ids = (&slot.app, &slot.id);
        let names: Vec<String> = got.offered.iter().chain(&got.left_out).cloned().collect();
        let fresh = self.registry_for(&cfg.preset, ids, &names);
        let specs = {
            let mut r = lock(&slot.registry);
            r.drop_kit_tools();
            for n in &names {
                if let Some(harness_tools::Handler::Engine(t)) = fresh.get(n).map(|e| &e.handler) {
                    r.add_engine(t.clone());
                }
            }
            r.place(&got.left_out);
            let mut s = r.specs();
            if !cfg.preset.tools.client {
                s.retain(|t| t.kind != ToolKind::Client);
            }
            s
        };
        self.apply(slot, LoopInput::Tools(specs)).await;
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The offer of a running session: the loop's configuration at creation,
//! the slot's registry, and the offer made again at a turn boundary when a
//! kit's revision moved or the app registered client tools.

use super::SessionOffer;
use crate::exec::lock;
use crate::host::{Inner, Slot};
use harness_core::*;
use harness_loop::Input as LoopInput;
use harness_preset::Preset;
use harness_tools::{Handler, Registry};
use std::sync::Arc;

impl Inner {
    /// A new session's loop configuration: what it is offered, what stays
    /// findable, the line naming that, and the batch width.
    pub(crate) fn offered_config(
        &self,
        preset: &Preset,
        ids: (&AppId, &SessionId),
        (profile, model): (Option<Profile>, Option<&str>),
    ) -> harness_loop::Config {
        let o = self.session_offer(preset, ids, (profile.as_ref(), model), &[]);
        let mut cfg = harness_loop::Config::new(preset.clone(), profile, o.offered);
        cfg.findable = o.findable;
        cfg.left_out_line = o.left_out_line;
        if let Some(w) = o.width {
            cfg.width = w;
        }
        cfg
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
        self.reoffer(slot).await;
    }

    /// Make the slot's offer again over its kits and the client tools its
    /// registry holds, place its registry's tools, and tell the loop.
    pub(crate) async fn reoffer(self: &Arc<Self>, slot: &Arc<Slot>) {
        let o = self.current_offer(slot);
        self.place_offer(slot, &o);
        let input = LoopInput::Offer {
            tools: o.offered,
            findable: o.findable,
            left_out_line: o.left_out_line,
        };
        self.apply(slot, input).await;
    }

    /// Today's offer, without changing the session or its registry.
    pub(crate) fn current_offer(&self, slot: &Slot) -> SessionOffer {
        let cfg = &slot.cfg;
        let ids = (&slot.app, &slot.id);
        let clients: Vec<ToolSpec> = {
            let r = lock(&slot.registry);
            let all = r
                .all_specs()
                .into_iter()
                .filter(|t| t.kind == ToolKind::Client);
            all.filter(|_| cfg.preset.tools.client).collect()
        };
        // The session's own model: the one it was started on, else the
        // preset's.
        let model = lock(&slot.meta).model.clone();
        let picked = (cfg.profile.as_ref(), model.as_deref());
        self.session_offer(&cfg.preset, ids, picked, &clients)
    }

    /// Put the offer's engine tools in the slot's registry, its client
    /// tools kept, and mark the findable ones.
    fn place_offer(&self, slot: &Slot, o: &SessionOffer) {
        let fresh = self.registry_for(&slot.cfg.preset, (&slot.app, &slot.id), &o.engine_names());
        let mut r = lock(&slot.registry);
        r.drop_kit_tools();
        for name in o.engine_names() {
            if let Some(Handler::Engine(t)) = fresh.get(&name).map(|e| &e.handler) {
                if r.get(&name).is_none() {
                    r.add_engine(t.clone());
                }
            }
        }
        let found: Vec<String> = o.findable.iter().map(|t| t.name.clone()).collect();
        r.place(&found);
    }
}

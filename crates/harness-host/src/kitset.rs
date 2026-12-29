// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The kits the host was given (`Deps.kits`, after the kits the deprecated
//! fields make), and the host's calls on all of them: each loops over the
//! kits once, in their order.

use crate::host::{Deps, Inner};
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_loop::Output;
use harness_skills::{SkillKit, SkillsKit};
use harness_toolkit::shell::ExecBackend;
use harness_tools::{Kit, Tool};
use std::sync::Arc;

/// The kits of a host built with `deps`: those the deprecated fields
/// stand for (files, web, browser, shell, skills, in the order the host
/// always registered their tools), `notify` with a notifier, then
/// `deps.kits`.
#[allow(deprecated)]
pub(crate) fn kits(deps: &Deps) -> Vec<Arc<dyn Kit>> {
    use harness_toolkit::{BrowserKit, FilesKit, ShellKit, WebKit};
    let mut kits: Vec<Arc<dyn Kit>> = Vec::new();
    if let Some(fs) = &deps.files {
        kits.push(FilesKit::new(fs.clone()));
    }
    if let Some(egress) = &deps.web.egress {
        let files = deps
            .files
            .clone()
            .map(|f| f as Arc<dyn harness_toolkit::files::FileSystem>);
        let kit = WebKit::with_files(
            egress.clone(),
            deps.web.search.clone(),
            files,
            deps.grants.clone(),
        );
        kits.push(kit);
    }
    if let Some(surface) = &deps.web.surface {
        kits.push(Arc::new(BrowserKit::new(surface.clone())));
    }
    match (&deps.exec, &deps.grants) {
        // A backend on Windows is left out: no danger reader for its shell.
        (Some(x), _) if x.platform() == "Windows" => {}
        (Some(x), Some(g)) => {
            let kit = ShellKit::builder(x.clone(), g.clone()).results(deps.results.clone());
            kits.push(kit.build());
        }
        // No shell tool without grants, but the backend's commands still
        // end with their sessions.
        (Some(x), None) => kits.push(Arc::new(Ends(x.clone()))),
        _ => {}
    }
    if let Some(store) = &deps.skills {
        kits.push(SkillsKit::new(store.clone()));
    }
    if let Some(n) = &deps.notifier {
        kits.push(harness_toolkit::notify::NotifyKit::new(n.clone()));
    }
    kits.extend(deps.kits.iter().cloned());
    crate::web::share_private(&kits);
    kits
}

/// `Err` for the first name two kits share, or with the text of the first
/// bad pattern of the person's refused sites: one is never dropped, which
/// would let its site through.
#[allow(deprecated)]
pub(crate) fn check(deps: &Deps, kits: &[Arc<dyn Kit>]) -> Result<(), String> {
    names_free(kits)?;
    harness_core::kits::sites::check_sites(&deps.web.deny, "deny")
}

/// `Err("kit name taken: <name>")` for the first name two kits share.
fn names_free(kits: &[Arc<dyn Kit>]) -> Result<(), String> {
    for (i, k) in kits.iter().enumerate() {
        if kits[..i].iter().any(|o| o.name() == k.name()) {
            return Err(format!("kit name taken: {}", k.name()));
        }
    }
    Ok(())
}

/// A command backend with no shell tools: only its `end`.
struct Ends(Arc<dyn ExecBackend>);

impl Kit for Ends {
    fn name(&self) -> &'static str {
        "shell"
    }

    fn tools(&self, _: &AppId, _: &SessionId, _: &SessionClass) -> Vec<Arc<dyn Tool>> {
        Vec::new()
    }

    fn end<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        self.0.end(sessions)
    }

    fn forget<'a>(&'a self, _: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>> {
        harness_core::future::ready(Ok(()))
    }
}

impl Inner {
    /// The engine tools a session of `app` could have: the configuration's,
    /// then each kit's.
    pub(crate) fn engine_tools(
        &self,
        app: &AppId,
        session: &SessionId,
        class: &SessionClass,
    ) -> Vec<Arc<dyn Tool>> {
        let mut tools = self.cfg.tools.clone();
        for k in &self.kits {
            tools.extend(k.tools(app, session, class));
        }
        if let Some(recall) = self.recall() {
            tools.extend(crate::memory_tools::tools(recall, &self.deps.scopes));
            tools.extend(crate::past::tools(&self.deps.store, recall));
        }
        tools.extend(self.helpers.tools());
        tools
    }

    /// The skills kit's tools and what each session may load, when the
    /// host has a skills kit.
    pub(crate) fn skills(&self) -> Option<&Arc<SkillKit>> {
        self.kits.iter().find_map(|k| {
            let any = k.as_any()?;
            any.downcast_ref::<SkillsKit>().map(SkillsKit::skills)
        })
    }

    /// Whether a cancelled call of `tool` ends by itself once its kit is
    /// asked to stop it.
    pub(crate) fn stops_itself(&self, tool: &dyn Tool) -> bool {
        let Some(member) = tool.kit() else {
            return false;
        };
        let of = |k: &&Arc<dyn Kit>| k.name() == member.kit;
        self.kits.iter().filter(of).any(|k| k.stops_calls())
    }

    /// A child was forked from `parent` at `seq` with the history
    /// `prefix`: before its `open`, every kit hears of it and the child may
    /// read the results kept for the calls that history holds.
    pub(crate) async fn forked(
        &self,
        parent: &SessionId,
        seq: Seq,
        child: &SessionId,
        prefix: &[SessionEvent],
    ) {
        for k in &self.kits {
            k.fork(parent, seq, child);
        }
        let calls: Vec<CallId> = prefix
            .iter()
            .filter_map(|e| match &e.event {
                Event::ToolCall(c) => Some(c.call.clone()),
                _ => None,
            })
            .collect();
        self.deps.results.link(parent, child, &calls).await;
    }

    /// A session was created or loaded, or forked from `from`.
    pub(crate) fn opened(
        &self,
        session: &SessionId,
        from: Option<&SessionId>,
        log: &[SessionEvent],
    ) {
        for k in &self.kits {
            k.open(session, from, log);
        }
        if let Some(recall) = self.recall() {
            recall.opened(session, log);
        }
    }

    /// What a session's loop gave for one input. A message counts as sent
    /// when its `user` event goes to the log, and only then: one that was
    /// refused, or is still waiting behind a running turn, has no event,
    /// so what the kits heard while a session runs is always what its log
    /// holds.
    pub(crate) fn heard(&self, slot: &crate::host::Slot, outs: &[Output]) {
        let session = &slot.id;
        // A helper's task is not heard as the person (AGT-04.3).
        let person = slot.cfg.preset.class != SessionClass::Delegated;
        self.live.done(session, outs);
        self.web_logged(session, outs);
        for o in outs {
            let Output::Event(e) = o else { continue };
            if let Some(recall) = self.recall() {
                recall.heard(e);
            }
            if let (Event::User(user), true) = (&e.event, person) {
                for k in &self.kits {
                    k.heard(session, &user.content);
                }
            }
            if let Event::Compacted(_) = &e.event {
                for k in &self.kits {
                    k.compacted(session);
                }
            }
        }
    }

    /// A call of the session was cancelled.
    pub(crate) fn stop_in_kits(&self, session: &SessionId, call: &CallId) {
        for k in self.kits.iter().rev() {
            k.stop(session, call);
        }
    }

    /// End what the sessions have running in the kits: their processes and
    /// the commands their calls wait on. A session that is purged or
    /// archived, and every session when the engine stops, leaves nothing
    /// running.
    pub(crate) async fn end_processes(&self, ids: &[SessionId]) {
        for k in self.kits.iter().rev() {
            k.end(ids).await;
        }
    }

    /// Delete what the kits keep for the sessions, the last kit first, then
    /// their kept results; the first failure ends it.
    pub(crate) async fn forget_in_kits(&self, ids: &[SessionId]) -> Result<(), String> {
        for k in self.kits.iter().rev() {
            k.forget(ids).await?;
        }
        self.deps.results.forget(ids).await;
        Ok(())
    }

    /// What the kits hold in memory for the sessions goes.
    pub(crate) fn drop_in_kits(&self, ids: &[SessionId]) {
        crate::exec::lock(&self.site_policy).forget(ids);
        for k in &self.kits {
            k.drop_sessions(ids);
        }
        if let Some(recall) = self.recall() {
            recall.drop_sessions(ids);
        }
    }
}

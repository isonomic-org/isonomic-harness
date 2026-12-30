// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A session's offer in the host (`docs/tools.md`): the kit tools the
//! filters and the count admit, then byte admission over every candidate.
//! What passed every filter but did not fit stays findable through
//! `find_tool`, named in one line of the system text; a tool that failed a
//! filter is in neither list.

mod refresh;

use crate::host::Inner;
use harness_core::kits::runtime::{runtime_spec, runtime_spec_bytes, FIND_TOOL, RESULT_READ};
use harness_core::offer::bytes::{fit, ByteCandidate, ByteClass};
use harness_core::offer::left_out::{left_out_line, LeftOut, LINE_LARGE, LINE_SMALL};
use harness_core::offer::{admit_split, offer, Admitted, KitCandidate};
use harness_core::skills::is_skill_tool;
use harness_core::*;
use harness_preset::Preset;
use harness_tools::{Handler, Registry};

/// What a session is offered.
#[derive(Clone, Debug, Default)]
pub(crate) struct SessionOffer {
    /// The tools sent to the model, in list order.
    pub offered: Vec<ToolSpec>,
    /// The tools found and run through `find_tool`, in admission order.
    pub findable: Vec<ToolSpec>,
    /// The line of the system text naming them.
    pub left_out_line: Option<String>,
    /// Calls of a parallel batch that run at once; `None`: no limit.
    pub width: Option<usize>,
}

impl SessionOffer {
    /// The engine tools the session's registry holds by name.
    pub(crate) fn engine_names(&self) -> Vec<String> {
        let names = self.offered.iter().chain(&self.findable);
        let engine = names.filter(|t| t.kind == ToolKind::Engine && t.name != FIND_TOOL);
        engine.map(|t| t.name.clone()).collect()
    }
}

/// `specs` in today's list order, with `result_read` and then `find_tool`
/// placed after the last engine tool, before client tools.
pub(crate) fn listed(mut specs: Vec<ToolSpec>, read: bool, find: bool) -> Vec<ToolSpec> {
    specs.retain(|t| t.name != RESULT_READ && t.name != FIND_TOOL);
    let at = specs
        .iter()
        .rposition(|t| t.kind == ToolKind::Engine)
        .map_or(0, |i| i + 1);
    let runtime = [(read, RESULT_READ), (find, FIND_TOOL)];
    let add = runtime
        .iter()
        .filter(|(on, _)| *on)
        .filter_map(|(_, n)| runtime_spec(n).map(|s| s.tool_spec()));
    let tail = specs.split_off(at);
    specs.extend(add);
    specs.extend(tail);
    specs
}

impl Inner {
    /// The kit tools a new session of `app` is offered, by name, and the
    /// ones that passed every filter but the count (findable): the
    /// preset's kits, kept to what the app's grants could cover and the
    /// capability table's budget. Interactive sessions only: host backends
    /// are not confined.
    pub(crate) fn kit_tools(
        &self,
        preset: &harness_preset::Preset,
        app: &AppId,
        session: &SessionId,
        profile: Option<&Profile>,
        model: Option<&str>,
    ) -> Admitted {
        let Some(grants) = &self.deps.grants else {
            return Admitted::default();
        };
        if preset.kits.is_empty() || preset.class != SessionClass::Interactive {
            return Admitted::default();
        }
        let model = model.unwrap_or(&preset.model.id);
        let budget = offer(profile, model, self.deps.model.caps(model).tools).kit_tools;
        if budget == 0 {
            return Admitted::default();
        }
        let engine = self.engine_tools(app, session, &preset.class);
        // The session's own attachments: its read tools, under a grant
        // that covers that folder only (rule 26.6 of the files doc).
        let attached = self.files().is_some_and(|f| f.has_attachments(session));
        let reads = |t: &std::sync::Arc<dyn harness_tools::Tool>| {
            attached && t.kit().is_some_and(|k| k.kit == "files" && k.core)
        };
        let mut held = grants.held(app, session);
        if attached {
            held.push(harness_core::access::HeldGrant {
                effect: Effect::ReadsPrivateData,
                scope: harness_core::access::Scope {
                    kind: ScopeKind::Folder,
                    id: harness_toolkit::files::attach::folder_id(session),
                    label: harness_toolkit::files::attach::LABEL.into(),
                },
                ask_first: false,
            });
        }
        // A helper only where one may start (AGT-02, 6.1).
        let delegates = harness_loop::depth_limit(preset.policy.max_delegation_depth) > 0
            && offer(profile, model, self.deps.model.caps(model).tools).helpers > 0;
        let tools: Vec<_> = engine
            .iter()
            .filter(|t| delegates || t.kit().is_none_or(|k| k.kit != "agents"))
            .filter(|t| t.offered(app) || reads(t))
            .filter_map(|t| t.kit().map(|k| (t.spec(), k)))
            .collect();
        let candidates: Vec<KitCandidate<'_>> = tools
            .iter()
            .map(|(spec, k)| KitCandidate {
                spec,
                kit: k.kit,
                core: k.core,
            })
            .collect();
        let mut got = admit_split(&preset.kits, &candidates, &held, budget);
        // Reading and stopping a process is of no use to a session that
        // cannot start one: without `run_command` offered, no other shell
        // tool is offered or findable.
        let shell = |n: &String| harness_core::kits::kit_spec(n).is_some_and(|k| k.kit == "shell");
        if !got.offered.iter().any(|n| n == "run_command") {
            got.offered.retain(|n| !shell(n));
            got.left_out.retain(|n| n == "run_command" || !shell(n));
        }
        got
    }

    /// The engine tools a session of `app` may call: the preset's
    /// allow-list, and the kit and skill tools admitted for it (`named`).
    pub(crate) fn registry_for(
        &self,
        preset: &harness_preset::Preset,
        (app, session): (&AppId, &SessionId),
        named: &[String],
    ) -> Registry {
        let mut r = Registry::new();
        for t in &self.engine_tools(app, session, &preset.class) {
            let name = t.spec().name;
            // A kit tool comes in only through the offer filters and a
            // skill tool only with a catalog, never by being named in
            // `tools.allow`.
            // The connection tools have no scope: a preset may still name
            // them in `tools.allow`, as the built-in chat preset does.
            let kitless = t
                .kit()
                .is_none_or(|k| k.kit == harness_core::kits::connectors::KIT);
            let free = kitless && !is_skill_tool(&name) && !crate::recall::is_memory_tool(&name);
            let allowed = free && preset.tools.allow.contains(&name);
            // A session's attachments bring the read tools without a
            // linked folder: `named` holds them only then.
            let core = t.kit().is_some_and(|k| k.core && k.kit == "files");
            if (allowed || named.contains(&name)) && (t.offered(app) || core) {
                r.add_engine(t.clone());
            }
        }
        // `result_read` runs over the host's store, in the calling session.
        if named.iter().any(|n| n == RESULT_READ) {
            r.add_engine(harness_tools::ResultRead::new(self.deps.results.clone()));
        }
        r
    }

    /// The offer of a session: kit filters and count, then byte admission
    /// over the engine tools, `result_read` and the app's `clients`.
    pub(crate) fn session_offer(
        &self,
        preset: &Preset,
        ids: (&AppId, &SessionId),
        (profile, model): (Option<&Profile>, Option<&str>),
        clients: &[ToolSpec],
    ) -> SessionOffer {
        let kits = self.kit_tools(preset, ids.0, ids.1, profile, model);
        let reg = self.registry_for(preset, ids, &kits.offered);
        let left = self.registry_for(preset, ids, &kits.left_out);
        let model = model.unwrap_or(&preset.model.id);
        let o = offer(profile, model, self.deps.model.caps(model).tools);
        let engine: Vec<ToolSpec> = reg
            .specs()
            .into_iter()
            .filter(|t| t.name != RESULT_READ)
            .collect();
        let count_left: Vec<ToolSpec> = kits
            .left_out
            .iter()
            .filter_map(|n| spec_of(&left, n))
            .collect();
        let keeps = |r: &Registry, t: &ToolSpec| match r.get(&t.name).map(|e| &e.handler) {
            Some(Handler::Engine(tool)) => tool.keeps(),
            _ => false,
        };
        let read = engine.iter().any(|t| keeps(&reg, t))
            || count_left.iter().any(|t| keeps(&left, t))
            || clients.iter().any(|t| !is_ask(t));
        let read_spec = runtime_spec(RESULT_READ).map(|s| s.tool_spec());
        let mut all: Vec<(ToolSpec, ByteClass)> = Vec::new();
        if let (true, Some(s)) = (read, &read_spec) {
            all.push((s.clone(), ByteClass::ResultRead));
        }
        for t in &engine {
            all.push((t.clone(), class_of(&reg, preset, t)));
        }
        // Ask tools are outside the bytes: their count bounds them.
        let (asks, mut clients): (Vec<ToolSpec>, Vec<ToolSpec>) =
            clients.iter().cloned().partition(is_ask);
        clients.sort_by(|a, b| a.name.cmp(&b.name));
        all.extend(clients.into_iter().map(|t| (t, ByteClass::Client)));
        if o.spec_bytes == 0 {
            let mut specs: Vec<ToolSpec> = all.into_iter().map(|(t, _)| t).chain(asks).collect();
            specs.sort_by(|a, b| a.name.cmp(&b.name));
            self.unblocked(ids.0, &preset.policy.deny, &mut specs);
            return SessionOffer {
                offered: listed(specs, read, false),
                ..SessionOffer::default()
            };
        }
        let candidates: Vec<ByteCandidate<'_>> = all
            .iter()
            .map(|(spec, class)| ByteCandidate {
                spec,
                class: *class,
            })
            .collect();
        let find_bytes = runtime_spec_bytes(FIND_TOOL);
        let mut got = fit(&candidates, o.spec_bytes, find_bytes);
        if !count_left.is_empty() && !got.find_tool {
            got = fit(&candidates, o.spec_bytes.saturating_sub(find_bytes), 0);
            got.find_tool = true;
        }
        let mut findable: Vec<(ToolSpec, ByteClass)> = all
            .iter()
            .filter(|(t, _)| got.left_out.contains(&t.name))
            .cloned()
            .collect();
        findable.extend(
            count_left
                .iter()
                .map(|t| (t.clone(), class_of(&left, preset, t))),
        );
        findable.sort_by_key(|(_, c)| *c);
        let findable: Vec<ToolSpec> = findable.into_iter().map(|(t, _)| t).collect();
        let mut offered: Vec<ToolSpec> = all
            .into_iter()
            .map(|(t, _)| t)
            .filter(|t| got.offered.contains(&t.name))
            .chain(asks)
            .collect();
        // Today's order: by name.
        offered.sort_by(|a, b| a.name.cmp(&b.name));
        // A tool a rule forbids outright is neither offered nor findable.
        let mut findable = findable;
        self.unblocked(ids.0, &preset.policy.deny, &mut offered);
        self.unblocked(ids.0, &preset.policy.deny, &mut findable);
        let read = offered.iter().any(|t| t.name == RESULT_READ);
        let small = matches!(profile, Some(Profile::Intel));
        let line = got.find_tool.then(|| {
            let shown: Vec<LeftOut<'_>> = findable
                .iter()
                .map(|t| LeftOut {
                    name: &t.name,
                    summary: (t.kind == ToolKind::Engine).then_some(t.description.as_str()),
                })
                .collect();
            let budget = if small { LINE_SMALL } else { LINE_LARGE };
            left_out_line(&shown, budget, !small)
        });
        SessionOffer {
            offered: listed(offered, read, got.find_tool),
            findable,
            left_out_line: line.flatten(),
            width: Some(o.batch_width),
        }
    }
}

/// An ask tool an app registered.
fn is_ask(t: &ToolSpec) -> bool {
    t.kind == ToolKind::Client && harness_core::ask::ask_spec(&t.name).is_some()
}

/// The spec of `name` in `r`.
fn spec_of(r: &Registry, name: &str) -> Option<ToolSpec> {
    r.get(name).map(|e| e.spec.clone())
}

/// Where an engine tool stands in byte admission.
fn class_of(r: &Registry, preset: &Preset, t: &ToolSpec) -> ByteClass {
    let kit = match r.get(&t.name).map(|e| &e.handler) {
        Some(Handler::Engine(tool)) => tool.kit(),
        _ => None,
    };
    match kit {
        Some(k) if k.core => ByteClass::KitCore,
        Some(_) => ByteClass::Kit,
        None if is_skill_tool(&t.name) => ByteClass::Skill,
        None if preset.tools.allow.contains(&t.name) => ByteClass::Allowed,
        None => ByteClass::Kit,
    }
}

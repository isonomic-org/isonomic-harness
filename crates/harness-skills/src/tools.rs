// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The skill tools over a [`SkillStore`]: `skill_view` loads a skill's
//! instructions or one of its files in parts that fit the session's result
//! cap, and `skill_search` finds skills the catalog had no room for. Both
//! have no effect and no scope. What they return is text for the model and
//! nothing else: no field of a skill reaches policy, grants, budgets or
//! the offered tools.
//! `skill_save` proposes a new personal skill (see [`crate::save`]).
//! A result names the root its text came from in its `meta`; the loop
//! counts a personal skill's text as untrusted content.

use crate::catalog::{self, Catalog, Selection, Skill};
use crate::loaded::Loaded;
use crate::store::{file_ok, Root, SkillStore};
use harness_core::access::Access;
use harness_core::future::BoxFuture;
use harness_core::skills::{SkillToolSpec, SKILL_SAVE, SKILL_SEARCH, SKILL_SPECS, SKILL_VIEW};
use harness_core::SessionEvent;
use harness_core::{AppId, Number, SessionId, ToolSpec, Value};
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

/// Error codes of the skill tools and stores.
pub mod errors {
    /// No such skill is offered or enabled.
    pub const NOT_FOUND: &str = "skills.not_found";
    /// The file name is not one `skill_view` shows.
    pub const FILE: &str = "skills.file";
    /// The skill has no such file.
    pub const NO_FILE: &str = "skills.no_file";
    /// No such part.
    pub const PART: &str = "skills.part";
    /// The skill no longer passes the format's rules.
    pub const INVALID: &str = "skills.invalid";
    /// The session offers no skills.
    pub const UNAVAILABLE: &str = "skills.unavailable";
    /// A skill of that name is already there: a save replaces nothing.
    pub const EXISTS: &str = "skills.exists";
    /// Every code of this module.
    pub const ALL: &[&str] = &[NOT_FOUND, FILE, NO_FILE, PART, INVALID, UNAVAILABLE, EXISTS];
}

/// The result cap when the capability table gives none.
pub const DEFAULT_CAP: usize = 8 * 1024;
/// The smallest cap the tools work to. Under it they refuse the call:
/// a result never passes its cap.
pub const MIN_CAP: usize = 1024;
/// The most skills a search returns.
pub const SEARCH_LIMIT: usize = 5;
/// The most of a file's name a result's first line shows, in bytes.
const SHOWN_FILE: usize = 120;
/// The most of the closing list of files, in bytes.
const SHOWN_FILES: usize = 200;
/// Room for the part numbers on a result's first line.
const PART_ROOM: usize = 96;

/// What one session may load.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    /// The session's owner app.
    pub app: AppId,
    /// Every skill the session may load, in offer order.
    pub skills: Vec<Skill>,
    /// The kits the session offers a tool of.
    pub kits: Vec<String>,
    /// Whether the session may propose a skill with `skill_save`.
    pub save: bool,
}

/// The skill tools and the sessions they serve.
pub struct SkillKit {
    pub(crate) store: Arc<dyn SkillStore>,
    sessions: Mutex<BTreeMap<SessionId, Arc<Offered>>>,
    loaded: Mutex<BTreeMap<SessionId, BTreeSet<Loaded>>>,
}

impl SkillKit {
    /// The kit over `store`.
    pub fn new(store: Arc<dyn SkillStore>) -> Arc<Self> {
        Arc::new(Self {
            store,
            sessions: Mutex::default(),
            loaded: Mutex::default(),
        })
    }

    /// `skill_view`, `skill_search` and `skill_save`, in the specs' order.
    pub fn tools(self: &Arc<Self>) -> Vec<Arc<dyn Tool>> {
        SKILL_SPECS
            .iter()
            .map(|spec| {
                Arc::new(SkillTool {
                    spec,
                    kit: self.clone(),
                }) as Arc<dyn Tool>
            })
            .collect()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<SessionId, Arc<Offered>>> {
        self.sessions.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The catalog for a new session of `app`: the store's enabled
    /// skills, read, checked and chosen by `selection`.
    pub async fn catalog(&self, app: &AppId, selection: &Selection<'_>) -> Catalog {
        if selection.entries == 0 || selection.sources.is_empty() {
            return Catalog::default();
        }
        let (skills, _) = catalog::load(&self.store.enabled(app).await);
        catalog::build(skills, selection)
    }

    /// A session starts with `catalog`: its skills can be loaded there.
    /// It may not save one.
    pub fn open(&self, session: &SessionId, app: &AppId, catalog: &Catalog, kits: &[String]) {
        self.open_with(session, app, catalog, kits, false);
    }

    /// As [`open`](Self::open); `save` says whether the session may
    /// propose a skill with `skill_save`.
    pub fn open_with(
        &self,
        session: &SessionId,
        app: &AppId,
        catalog: &Catalog,
        kits: &[String],
        save: bool,
    ) {
        let offered = Offered {
            app: app.clone(),
            skills: catalog.skills.clone(),
            kits: kits.to_vec(),
            save,
        };
        self.lock().insert(session.clone(), Arc::new(offered));
    }

    /// A fork is offered what its parent is.
    pub fn fork(&self, from: &SessionId, to: &SessionId) {
        let mut sessions = self.lock();
        if let Some(o) = sessions.get(from).cloned() {
            sessions.insert(to.clone(), o);
        }
    }

    /// Purged sessions are forgotten.
    pub fn forget(&self, sessions: &[SessionId]) {
        self.lock().retain(|id, _| !sessions.contains(id));
        self.shown().retain(|id, _| !sessions.contains(id));
    }

    pub(crate) fn shown(&self) -> std::sync::MutexGuard<'_, BTreeMap<SessionId, BTreeSet<Loaded>>> {
        self.loaded.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Set the session's loaded set from its log (on open and on fork).
    pub fn loaded(&self, session: &SessionId, events: &[SessionEvent]) {
        self.shown()
            .insert(session.clone(), crate::loaded::from_log(events));
    }

    /// A compaction happened: the loaded set is emptied, so a load shows
    /// the text whole again.
    pub fn compacted(&self, session: &SessionId) {
        self.shown().remove(session);
    }

    /// What a session may load.
    pub fn offered(&self, session: &SessionId) -> Option<Arc<Offered>> {
        self.lock().get(session).cloned()
    }
}

struct SkillTool {
    spec: &'static SkillToolSpec,
    kit: Arc<SkillKit>,
}

pub(crate) fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    input.get(key).and_then(Value::as_str).unwrap_or("").trim()
}

/// At most `max` bytes of `s`, cut at a character boundary, marked when cut.
pub(crate) fn clip(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_owned();
    }
    let mut at = max.saturating_sub(3);
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    format!("{}...", &s[..at])
}

/// `text` in parts of at most `room` bytes that join back to it exactly.
/// A part ends after a line break when its room holds one, and always at a
/// character boundary. Empty text is one empty part; `room` under 4 is
/// taken as 4, the longest character.
pub fn parts(text: &str, room: usize) -> Vec<&str> {
    let room = room.max(4);
    let mut out = Vec::new();
    let mut rest = text;
    while rest.len() > room {
        let mut end = room;
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        if let Some(i) = rest[..end].rfind('\n') {
            end = i + 1;
        }
        out.push(&rest[..end]);
        rest = &rest[end..];
    }
    out.push(rest);
    out
}

fn fail(code: &str, message: &str, cap: usize) -> ToolDone {
    ToolDone::error(code, &clip(message, cap))
}

mod message;

/// The same page boundaries and headers for skill_view and an explicit
/// selection. A model without skill_view gets a reason instead of a link.
fn page(
    skill: &Skill,
    file: &str,
    body: &str,
    files: &[String],
    cap: usize,
    requested: Option<&Value>,
    can_page: bool,
) -> Result<(String, usize, usize), String> {
    let list = |lead: &str| clip(&format!("{lead}{}", files.join(", ")), SHOWN_FILES);
    let mut head = format!("Skill {} ({})", skill.name, skill.at.root.as_str());
    if !file.is_empty() {
        head.push_str(&format!(", file {}", clip(file, SHOWN_FILE)));
    }
    // The list of files closes the instructions' last part.
    let foot = match (file.is_empty(), files.is_empty()) {
        (true, false) => format!("\n\n{}", list("Files, shown with file: ")),
        _ => String::new(),
    };
    let room = cap.saturating_sub(head.len() + PART_ROOM + foot.len());
    let chunks = parts(body, room);
    let total = chunks.len();
    let part = match requested {
        None | Some(Value::Null) => 1,
        Some(Value::Number(Number::Unsigned(n))) if (1..=total as u64).contains(n) => *n as usize,
        Some(_) => {
            let msg = format!(
                "{} has {total} part(s); part is a number from 1.",
                skill.name
            );
            return Err(msg);
        }
    };
    let next = match part < total {
        true if can_page => format!(" Next: part {}.", part + 1),
        true => " More parts require skill_view, unavailable in this session.".to_owned(),
        false => String::new(),
    };
    let last = if part == total { foot.as_str() } else { "" };
    let shown = format!(
        "{head}: part {part} of {total}.{next}\n\n{}{last}",
        chunks[part - 1]
    );
    Ok((shown, part, total))
}

impl SkillTool {
    fn cap(cx: &ToolCtx) -> usize {
        cx.result_cap.unwrap_or(DEFAULT_CAP)
    }

    /// What the session of `cx` is offered, when the tools can work
    /// there; otherwise why not, as the call's result.
    fn offered(&self, cx: &ToolCtx) -> Result<Arc<Offered>, &'static str> {
        let offered = self.kit.offered(&cx.session);
        let Some(offered) = offered.filter(|o| o.app == cx.app) else {
            return Err("This session offers no skills.");
        };
        let cap = Self::cap(cx);
        if cap < MIN_CAP {
            let msg = "The result cap is too small for skills.";
            return Err(&msg[..msg.len().min(cap)]);
        }
        Ok(offered)
    }

    async fn view(&self, input: &Value, cx: &ToolCtx, offered: &Offered) -> ToolDone {
        let cap = Self::cap(cx);
        let store = &self.kit.store;
        let (name, file) = (text(input, "name"), text(input, "file"));
        let Some(known) = offered.skills.iter().find(|s| s.name == name) else {
            let names: Vec<&str> = offered.skills.iter().map(|s| s.name.as_str()).collect();
            let msg = format!(
                "No skill named {} is offered. Skills: {}.",
                clip(name, SHOWN_FILE),
                names.join(", ")
            );
            return fail(errors::NOT_FOUND, &msg, cap);
        };
        // The store answers again as the call runs: a skill switched off
        // or changed since the session started is judged as it is now.
        let Some(stored) = store.skill(&cx.app, &known.at).await else {
            let msg = format!("{name} is no longer enabled.");
            return fail(errors::NOT_FOUND, &msg, cap);
        };
        let skill = match catalog::read_skill(&stored) {
            Ok(s) if s.kits.iter().all(|k| offered.kits.contains(k)) => s,
            Ok(_) => {
                let msg = format!("{name} needs tools this session does not offer.");
                return fail(errors::NOT_FOUND, &msg, cap);
            }
            Err(r) => {
                let msg = format!("{name} cannot be read: {}", r.reasons.join("; "));
                return fail(errors::INVALID, &msg, cap);
            }
        };
        // The store's list passes the tool's own rule before it is shown.
        let mut files = store.files(&cx.app, &skill.at).await.unwrap_or_default();
        files.retain(|f| file_ok(f));
        let list = |lead: &str| clip(&format!("{lead}{}", files.join(", ")), SHOWN_FILES);
        let body = if file.is_empty() {
            let doc = crate::header::read(&stored.document);
            doc.map(|d| d.body.to_owned()).unwrap_or_default()
        } else if !file_ok(file) {
            let msg = "Only files under references/ or assets/ can be shown. Run a script with a command.";
            return fail(errors::FILE, msg, cap);
        } else {
            match store.read(&cx.app, &skill.at, file).await {
                Ok(text) => text,
                Err(e) if e.code == errors::NO_FILE && !files.is_empty() => {
                    let msg = format!("{} {}.", e.message, list("Its files: "));
                    return fail(e.code, &msg, cap);
                }
                Err(e) => return fail(e.code, &e.message, cap),
            }
        };
        let (shown, part, total) =
            match page(&skill, file, &body, &files, cap, input.get("part"), true) {
                Ok(page) => page,
                Err(msg) => return fail(errors::PART, &msg, cap),
            };
        let seen = Loaded {
            skill: skill.name.clone(),
            file: file.to_owned(),
            part: part as u32,
            hash: skill.hash.clone(),
        };
        let again = !self
            .kit
            .shown()
            .entry(cx.session.clone())
            .or_default()
            .insert(seen);
        if file.is_empty() && !again {
            store.used(&cx.app, &skill.at, cx.now).await;
        }
        let mut facts = vec![
            ("skill", Value::from(skill.name.as_str())),
            ("root", Value::from(skill.at.root.as_str())),
            ("hash", Value::from(skill.hash.as_str())),
            ("part", Value::from(part as u64)),
            ("parts", Value::from(total as u64)),
        ];
        if let Some(v) = &skill.version {
            facts.push(("version", Value::from(v.as_str())));
        }
        if !file.is_empty() {
            facts.push(("file", Value::from(file)));
        }
        let shown = match again {
            true => crate::loaded::stub(part as u32, total as u32),
            false => shown,
        };
        let mut done = ToolDone::ok(clip(&shown, cap));
        done.meta = Some(Value::object(facts));
        done
    }

    fn search(&self, input: &Value, cx: &ToolCtx, offered: &Offered) -> ToolDone {
        let cap = Self::cap(cx);
        let query = text(input, "query");
        if query.is_empty() {
            return fail("tool.input", "query is the words to look for.", cap);
        }
        let found = crate::search::search(&offered.skills, query, SEARCH_LIMIT);
        if found.is_empty() {
            return ToolDone::ok("No skill matches. Try other words.");
        }
        let lines: Vec<String> = found
            .iter()
            .map(|s| format!("- {}: {}", s.name, s.summary))
            .collect();
        let shown = format!("Load one with skill_view.\n{}", lines.join("\n"));
        let mut done = ToolDone::ok(clip(&shown, cap));
        // A personal skill's summary is the person's or an import's text:
        // the result says so, and the session then holds untrusted content.
        if found.iter().any(|s| s.at.root == Root::Personal) {
            let mut roots: Vec<&str> = found.iter().map(|s| s.at.root.as_str()).collect();
            roots.sort_unstable();
            roots.dedup();
            done.meta = Some(Value::object([("roots", Value::from(roots))]));
        }
        done
    }
}

impl Tool for SkillTool {
    fn spec(&self) -> ToolSpec {
        self.spec.tool_spec()
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let offered = match self.offered(cx) {
                Ok(o) => o,
                Err(msg) => return ToolOutput::Done(ToolDone::error(errors::UNAVAILABLE, msg)),
            };
            ToolOutput::Done(match self.spec.name {
                SKILL_VIEW => {
                    let mut done = self.view(input, cx, &offered).await;
                    // A refusal about a personal skill names its root, as
                    // a loaded part does: what it quotes (a file's name, a
                    // header's fault) is that skill's own text.
                    let name = text(input, "name");
                    let personal = |s: &&Skill| s.name == name && s.at.root == Root::Personal;
                    if let (None, Some(skill)) = (&done.meta, offered.skills.iter().find(personal))
                    {
                        done.meta = Some(Value::object([
                            ("skill", Value::from(skill.name.as_str())),
                            ("root", Value::from(skill.at.root.as_str())),
                        ]));
                    }
                    done
                }
                SKILL_SEARCH => self.search(input, cx, &offered),
                SKILL_SAVE => {
                    let cap = Self::cap(cx);
                    let saved = crate::save::save(&*self.kit.store, input, cx, &offered).await;
                    saved.unwrap_or_else(|(code, msg)| fail(code, &msg, cap))
                }
                _ => ToolDone::error(errors::UNAVAILABLE, "Not a skill tool."),
            })
        })
    }

    /// Only `skill_save` touches anything: the person's own skills. What
    /// it would save is checked here, before the person is asked.
    fn access<'a>(
        &'a self,
        input: &'a Value,
        cx: &'a ToolCtx,
    ) -> Option<BoxFuture<'a, Result<Access, ToolDone>>> {
        (self.spec.name == SKILL_SAVE).then(|| -> BoxFuture<'a, Result<Access, ToolDone>> {
            Box::pin(async move {
                let offered = self
                    .offered(cx)
                    .map_err(|msg| ToolDone::error(errors::UNAVAILABLE, msg))?;
                let cap = Self::cap(cx);
                let access = crate::save::access(&*self.kit.store, input, cx, &offered).await;
                access.map_err(|(code, msg)| fail(code, &msg, cap))
            })
        })
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What an action does in the scripted browser: how long it takes by the
//! scripted clock, then its effect on the page, the page's events and the
//! sentence that reports them.

use super::doc::Kind;
use super::state::{err, log, stale, State};
use crate::browser::report::{changed, Change};
use crate::browser::text::render;
use crate::browser::{
    Acted, Action, Dialog, DialogKind, PageEvent, Target, MAX_DIALOG, MAX_DIALOGS, MAX_PAGES,
    SETTLE_MS, WAIT_MS, WAIT_SETTLE_MS,
};
use crate::web::address::{is_web, scheme_of};
use crate::web::parts::clip;
use crate::web::WebResult;
use harness_core::kits::browser_errors as code;

/// What an action will be, decided when it starts.
pub(super) struct Plan {
    /// When it ends, by the scripted clock.
    pub(super) until: u64,
    /// A wait's outcome: its words, whether it waits for them to go,
    /// whether it is met, and its bound in seconds.
    wait: Option<(String, bool, bool, u64)>,
    loading: bool,
}

/// A wait's words, and whether it waits for them to go.
pub(crate) fn wait_words(text: &str) -> (String, bool) {
    let text = text.trim();
    match text.strip_prefix("gone:") {
        Some(rest) => (rest.trim().to_owned(), true),
        None => (text.to_owned(), false),
    }
}

impl State {
    /// Check the target is still current and decide how long the action
    /// takes.
    pub(super) fn plan(&mut self, at: &Target, action: Action, text: &str) -> WebResult<Plan> {
        let now = self.target(&at.session, &at.page, at.element.as_deref(), action)?;
        if now.state != at.state || now.site != at.site || now.dialog != at.dialog {
            return stale();
        }
        let (_, doc) = self.doc_of(&at.session, &at.page);
        let item = at
            .element
            .as_deref()
            .and_then(|e| self.item(&at.session, &at.page, e));
        let mut plan = Plan {
            until: self.now,
            wait: None,
            loading: doc.restless,
        };
        if let Some(i) = item.filter(|_| action == Action::Click) {
            plan.until += doc.items[i].does.slow;
        }
        if action != Action::Wait {
            if doc.restless {
                plan.until += SETTLE_MS;
            }
            return Ok(plan);
        }
        let (words, gone) = wait_words(text);
        if words.is_empty() {
            let bound = if doc.restless { WAIT_SETTLE_MS } else { 0 };
            plan.until += bound;
            plan.wait = Some((words, false, !doc.restless, WAIT_SETTLE_MS / 1000));
            return Ok(plan);
        }
        let wanted = words.to_lowercase();
        let page = render(&self.nodes(&at.session, &at.page)).to_lowercase();
        let deadline = self.now + WAIT_MS;
        let now = self.now;
        let tab = self.tab(&at.session, &at.page)?;
        let shows = page.contains(&wanted);
        let met_at = match (gone, shows) {
            (true, false) | (false, true) => Some(now),
            (true, true) => None,
            (false, false) => tab
                .extras
                .iter()
                .filter(|(when, t)| *when <= deadline && t.to_lowercase().contains(&wanted))
                .map(|(when, _)| *when)
                .min(),
        };
        plan.until = met_at.unwrap_or(deadline).max(now);
        plan.wait = Some((words, gone, met_at.is_some(), WAIT_MS / 1000));
        plan.loading = false;
        Ok(plan)
    }

    /// The action, done at the end of its time.
    pub(super) fn finish(
        &mut self,
        at: &Target,
        action: Action,
        text: &str,
        plan: Plan,
    ) -> WebResult<Acted> {
        // The person took over while it ran: its view is dropped.
        self.free(&at.session)?;
        let (session, page) = (&at.session, at.page.as_str());
        let before = render(&self.nodes(session, page));
        let (_, doc) = self.doc_of(session, page);
        let item = at
            .element
            .as_deref()
            .and_then(|e| self.item(session, page, e));
        let mut events = Vec::new();
        let mut change = None;
        let mut goes: Option<String> = None;
        let mut back = false;
        let now = self.now;
        match action {
            Action::Back => {
                let tab = self.tab(session, page)?;
                if tab.history.len() > 1 {
                    goes = tab.history.iter().rev().nth(1).cloned();
                    back = true;
                }
            }
            Action::Wait => {
                let (words, gone, met, seconds) = plan.wait.clone().unwrap_or_default();
                change = Some(Change::Waited {
                    words,
                    gone,
                    met,
                    seconds,
                });
            }
            Action::Accept | Action::Dismiss => {
                let tab = self.tab(session, page)?;
                let Some((dialog, _)) = tab.dialogs.pop_front() else {
                    return stale();
                };
                let accepted = action == Action::Accept;
                if let (true, Some(default)) = (accepted, &dialog.default) {
                    let answer = if text.is_empty() { default } else { text };
                    self.answers.push(answer.to_owned());
                }
                change = Some(Change::Answered {
                    accepted,
                    text: dialog.text,
                });
            }
            Action::Type => {
                if let Some(i) = item {
                    self.tab(session, page)?.values.insert(i, text.to_owned());
                }
            }
            Action::Select => {
                let Some(i) = item else { return stale() };
                let Kind::Select(options) = &doc.items[i].kind else {
                    return stale();
                };
                let label = choose(options, text)?;
                self.tab(session, page)?.values.insert(i, label);
            }
            Action::Submit => {
                goes = match item.map(|i| &doc.items[i].kind) {
                    Some(Kind::Button(Some(to))) => Some(to.clone()),
                    _ => doc.form().map(str::to_owned),
                };
            }
            Action::Click => {
                let Some(i) = item else { return stale() };
                let it = &doc.items[i];
                match &it.kind {
                    Kind::Link(to) if !is_web(to) => {
                        let scheme = scheme_of(to).unwrap_or_default();
                        events.push(PageEvent::HandOff { scheme });
                    }
                    Kind::Link(to) | Kind::Button(Some(to)) => goes = Some(to.clone()),
                    Kind::Checkbox => {
                        let tab = self.tab(session, page)?;
                        if !tab.flipped.remove(&i) {
                            tab.flipped.insert(i);
                        }
                    }
                    _ => {}
                }
                self.effects(at, i, now, &mut events)?;
            }
            Action::Press | Action::Hover | Action::Scroll => {}
        }
        let navigated = goes.is_some();
        if let Some(to) = goes {
            let to = match back {
                true => to,
                false => self.follow(session, &to)?,
            };
            self.go(session, page, to, back);
        }
        events.extend(std::mem::take(&mut self.tab(session, page)?.events));
        let mut view = self.view(session, page)?;
        view.loading = plan.loading;
        let change = match (change, navigated) {
            (Some(c), _) => c,
            (None, true) => Change::Went {
                address: view.address.clone(),
            },
            (None, false) if view.text == before && events.is_empty() => Change::Nothing,
            (None, false) => Change::Changed,
        };
        Ok(Acted {
            changed: changed(&change, &events),
            navigated,
            view,
        })
    }

    /// What clicking item `i` makes the page do beside leading on.
    fn effects(
        &mut self,
        at: &Target,
        i: usize,
        now: u64,
        events: &mut Vec<PageEvent>,
    ) -> WebResult<()> {
        let (session, page) = (&at.session, at.page.as_str());
        let (_, doc) = self.doc_of(session, page);
        let does = doc.items[i].does.clone();
        if let Some(text) = &does.alert {
            let text = clip(text, MAX_DIALOG);
            events.push(PageEvent::Message { text });
        }
        let mut held = Vec::new();
        if let Some(text) = &does.confirm {
            held.push((DialogKind::Confirm, text, None));
        }
        if let Some((text, default)) = &does.prompt {
            held.push((DialogKind::Prompt, text, Some(default.clone())));
        }
        let tab = self.tab(session, page)?;
        for (kind, text, default) in held {
            let text = clip(text, MAX_DIALOG);
            tab.dialogs.push_back((
                Dialog {
                    kind,
                    text,
                    default,
                },
                now,
            ));
            if tab.dialogs.len() > MAX_DIALOGS {
                tab.dialogs.pop_back();
                events.push(PageEvent::Dismissed { count: 1 });
            }
        }
        if let Some((text, after)) = &does.reveal {
            tab.extras.push((now + after, text.clone()));
        }
        for n in 1..=does.errors {
            log(tab, "error", &format!("Uncaught Error: failure {n}"));
        }
        if let Some((name, kind, address)) = does.download {
            let name = clip(&name, 120);
            events.push(PageEvent::Download {
                name,
                kind,
                address,
            });
        }
        if let Some(what) = does.permission {
            events.push(PageEvent::Permission { what });
        }
        if does.chooser {
            events.push(PageEvent::Chooser);
        }
        if let Some(url) = does.window {
            let open = self.sessions.get(session).map_or(0, |b| b.tabs.len());
            match (open < MAX_PAGES, self.follow(session, &url)) {
                (true, Ok(to)) => {
                    let id = self.new_tab(session);
                    self.go(session, &id, to, false);
                    events.push(PageEvent::Opened { page: id });
                }
                (false, _) => events.push(PageEvent::OpenRefused),
                (true, Err(_)) => {}
            }
        }
        Ok(())
    }
}

/// The option whose label is `text`, or the one that contains it.
fn choose(options: &[String], text: &str) -> WebResult<String> {
    if let Some(o) = options.iter().find(|o| *o == text) {
        return Ok(o.clone());
    }
    let wanted = text.to_lowercase();
    let near: Vec<&String> = options
        .iter()
        .filter(|o| o.to_lowercase().contains(&wanted))
        .collect();
    let words = clip(text, 80);
    match near.as_slice() {
        [one] => Ok((*one).clone()),
        [] => err(code::FAILED, format!("No option contains \"{words}\".")),
        many => {
            let mut shown: Vec<String> = many.iter().take(5).map(|o| (*o).clone()).collect();
            if many.len() > 5 {
                shown.push(format!("and {} more", many.len() - 5));
            }
            let count = match many.len() {
                2 => "Two".to_owned(),
                n => n.to_string(),
            };
            err(
                code::FAILED,
                format!(
                    "{count} options contain \"{words}\": {}. Give the whole label.",
                    shown.join(", ")
                ),
            )
        }
    }
}

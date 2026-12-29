// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `read_url`: an address judged as text at the access step; at the run,
//! a page from the session's cache or a counted, checked and pinned read,
//! shown in parts that fit the cap, or as the lines that hold `find`.

use super::*;
use crate::web::parts::{parts, pick};
use crate::web::text::{find_lines, NEEDS_SCRIPTS, NEEDS_SCRIPTS_OPEN, NO_TEXT, WAS_CUT};
use crate::web::{Follow, Page, ReadHow};

/// The words of a call's `find`, or `None` when it is empty or absent.
fn find_of(input: &Value) -> Option<&str> {
    Some(text(input, "find")).filter(|f| !f.is_empty())
}

/// What a page's body is before it is cut: its text, the cut line, and
/// the script hint, which goes first when the page is in more than one
/// part so it is seen at once.
fn body_of(page: &Page, browser: bool, budget: usize) -> String {
    let mut body = match page.text.is_empty() {
        true => NO_TEXT.to_owned(),
        false => page.text.clone(),
    };
    if (page.cut || page.needs_scripts) && !body.ends_with('\n') {
        body.push('\n');
    }
    if page.cut {
        body.push_str(WAS_CUT);
    }
    if !page.needs_scripts {
        return body;
    }
    let hint = match browser {
        true => NEEDS_SCRIPTS_OPEN,
        false => NEEDS_SCRIPTS,
    };
    let at_end = format!("{body}{hint}");
    match parts(&at_end, budget).len() {
        1 => at_end,
        _ => format!("{hint}{body}"),
    }
}

impl State {
    fn keep_page(&mut self, sites: &SiteRules, url: &str, now: harness_core::Millis, page: &Page) {
        // A rule update during the read already cleared the cache.
        if &self.open.sites == sites {
            self.cache.put(url, now, page.clone());
        }
    }
}

impl WebTool {
    pub(super) fn resolve_read(
        &self,
        input: &Value,
        cx: &ToolCtx,
    ) -> Result<(Access, Resolved), WebError> {
        let url = text(input, "url");
        if url.is_empty() {
            return Err(bad_input(
                "read_url needs `url`: a full address starting with https://.",
            ));
        }
        from_one(input, "part")?;
        // Only the address's text is judged here. The name is looked up
        // when the call runs, after it is allowed: a lookup made before
        // that would carry a name the model chose out of the machine even
        // for a call the person then denies.
        let parsed = self.kit.screened(&cx.session, url)?;
        let chosen = self.kit.chosen(&cx.session, &parsed.url);
        let preview = vec![item("Address", parsed.url.as_str())];
        let resolved = Resolved::Read {
            app: cx.app.clone(),
            url: parsed.url,
            chosen,
            upgraded: parsed.upgraded,
        };
        Ok((web_access("pages", preview), resolved))
    }

    /// The page at `url`: from the cache when the call asks for a later
    /// part or a search in the page and a young copy is kept, else read
    /// and kept. An approved call follows redirects only on the address's
    /// site, so it takes no kept page that was redirected: that page may
    /// have been reached on another site. A change of the site lists
    /// empties the cache.
    async fn page(
        &self,
        input: &Value,
        cx: &ToolCtx,
        url: &str,
        chosen: Chosen,
    ) -> Result<(Page, bool), WebError> {
        let later = from_one(input, "part")?.unwrap_or(1) > 1 || find_of(input).is_some();
        let follow = match cx.approved {
            true => Follow::SameSite,
            false => Follow::Any,
        };
        let (cached, sites) = self.kit.with(&cx.session, |s| {
            let cached = later.then(|| s.cache.get(url, cx.now).cloned()).flatten();
            let cached = cached.filter(|p| follow == Follow::Any || p.redirects == 0);
            (cached, s.open.sites.clone())
        });
        if let Some(page) = cached {
            return Ok((page, true));
        }
        let host = parse(url).map(|p| p.host).unwrap_or_default();
        let admitted = self
            .kit
            .with(&cx.session, |s| s.window.admit(&host, cx.now));
        if let Err(wait) = admitted {
            return Err(WebError::new(
                web_errors::RATE_LIMITED,
                format!("10 requests to {host} in the last minute. Wait {wait} s."),
            ));
        }
        let at = self.kit.egress.check(&cx.app, url).await?;
        let how = ReadHow {
            chosen,
            follow,
            sites: &sites,
        };
        let page = self.kit.egress.read_with(&at, how).await?;
        self.kit.with(&cx.session, |s| {
            s.keep_page(&sites, url, cx.now, &page);
        });
        Ok((page, false))
    }

    pub(super) async fn read(
        &self,
        input: &Value,
        cx: &ToolCtx,
        url: &str,
        chosen: Chosen,
        upgraded: bool,
    ) -> ToolDone {
        let cap = cap(cx);
        let (page, cached) = match self.page(input, cx, url, chosen).await {
            Ok(p) => p,
            Err(mut e) => {
                // What is not read as text can still be kept as a file.
                let keepable = e.code == web_errors::TOO_LARGE
                    || (e.code == web_errors::NOT_TEXT && !e.message.contains("no content type"));
                if keepable && self.kit.saves() {
                    e.message.push_str(" Use save_url to keep it.");
                }
                return fail(e, cap);
            }
        };
        let mut head = String::new();
        if !page.title.trim().is_empty() {
            head.push_str(&clip(page.title.trim(), 120));
            head.push('\n');
        }
        let address = crate::web::secret::hide_credentials(&page.url);
        head.push_str(&clip(&address, 300));
        if upgraded {
            head.push_str(" (read over https)");
        }
        head.push('\n');
        let budget = room(cap, head.len());
        let browser = self.kit.with(&cx.session, |s| s.open.browser);
        let whole = body_of(&page, browser, budget);
        let body = match find_of(input) {
            None => whole,
            Some(find) => match find_lines(&whole, find, budget) {
                found if found.is_empty() => {
                    format!("Nothing on the page contains \"{}\".\n", clip(find, 80))
                }
                found => found,
            },
        };
        let wanted = from_one(input, "part").unwrap_or(None);
        let part = match pick(&body, budget, wanted) {
            Ok(p) => p,
            Err(n) => return no_such_part(n),
        };
        let mut done = ToolDone::ok(clip(&format!("{head}{}{}", part.line, part.text), cap));
        let chosen_by = match chosen {
            Chosen::Person => "person",
            Chosen::Model => "model",
        };
        done.meta = Some(Value::object([
            ("scope", Value::from("pages")),
            ("backend", Value::from(self.kit.egress.backend())),
            ("address", Value::from(page.url.as_str())),
            ("part", Value::from(part.number as u64)),
            ("parts", Value::from(part.of as u64)),
            ("chosen_by", Value::from(chosen_by)),
            ("redirects", Value::from(u64::from(page.redirects))),
            ("cached", Value::from(cached)),
            ("cut", Value::from(page.cut)),
        ]));
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_finishing_after_a_rule_change_stays_out_of_the_cache() {
        let mut state = State::default();
        let original = state.open.sites.clone();
        let url = "https://a.example/";
        let page = Page::new("https://b.example/", "B", "Text");
        state.open.sites = original.with_denied(&["b.example".into()]).unwrap();
        state.keep_page(&original, url, 1, &page);
        assert!(state.cache.is_empty());
    }
}

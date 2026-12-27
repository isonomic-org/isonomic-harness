// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `web_search`: a query judged as text at the access step; at the run, a
//! counted search with the recency asked, hits taken best first with
//! duplicates and refused sites left out, each given an equal share of the
//! cap.

use super::*;
use crate::web::secret::hide_credentials;
use crate::web::SearchHit;

/// Whether `date` is `YYYY-MM-DD`.
fn is_date(date: &str) -> bool {
    let b = date.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// The hits to print, best first, and how many the site lists left out:
/// an address that does not parse, or whose normal form was taken, is
/// skipped.
fn kept(hits: Vec<SearchHit>, sites: &SiteRules) -> (Vec<SearchHit>, usize) {
    let (mut seen, mut out, mut dropped) = (Vec::new(), Vec::new(), 0);
    for h in hits {
        let Ok(p) = parse(h.address.trim()) else {
            continue;
        };
        if seen.contains(&p.url) {
            continue;
        }
        seen.push(p.url);
        if sites.refuses(&p.host) {
            dropped += 1;
            continue;
        }
        if out.len() < MAX_RESULTS {
            out.push(h);
        }
    }
    (out, dropped)
}

/// One hit in `share` bytes: the address first, then the title, then as
/// much of the extract as is left, with its date when there is room.
fn printed(i: usize, h: &SearchHit, share: usize) -> String {
    let address = clip(&hide_credentials(h.address.trim()), share / 2);
    let title = clip(h.title.trim(), share.saturating_sub(address.len()) / 2);
    let left = share.saturating_sub(address.len() + title.len());
    let words = h.snippet.split_whitespace().collect::<Vec<_>>().join(" ");
    let date = match h.published.as_deref() {
        Some(d) if is_date(d) => format!(" ({d})"),
        _ => String::new(),
    };
    let snippet = match left.saturating_sub(date.len()) {
        room if room >= 20 || date.is_empty() => format!("{}{date}", clip(&words, room)),
        _ => clip(&words, left),
    };
    format!("{}. {title}\n   {address}\n   {snippet}\n", i + 1)
}

impl WebTool {
    pub(super) fn resolve_search(
        &self,
        input: &Value,
        cx: &ToolCtx,
    ) -> Result<(Access, Resolved), WebError> {
        let query = text(input, "query");
        if query.is_empty() {
            return Err(bad_input(
                "web_search needs `query`: the words to search for.",
            ));
        }
        if query.len() > MAX_QUERY {
            return Err(bad_input("The query is over 512 bytes. Use fewer words."));
        }
        let recent = match text(input, "recent") {
            "" => None,
            word => Some(
                Recent::named(word)
                    .ok_or_else(|| bad_input("recent is day, week, month or year."))?,
            ),
        };
        let secret = self
            .kit
            .with(&cx.session, |s| carries_secret(query, &s.private));
        if secret {
            return Err(WebError::new(
                web_errors::SECRET_IN_ADDRESS,
                "The query carries what looks like a key or token. Secrets are not sent to a search service.",
            ));
        }
        let mut preview = vec![item("Search for", query)];
        if let Some(r) = recent {
            preview.push(item("Recent", r.name()));
        }
        let resolved = Resolved::Search {
            query: query.to_owned(),
            recent,
        };
        Ok((web_access("search", preview), resolved))
    }

    pub(super) async fn search(
        &self,
        cx: &ToolCtx,
        query: &str,
        recent: Option<Recent>,
    ) -> ToolDone {
        let cap = cap(cx);
        let Some(provider) = &self.kit.search else {
            return ToolDone::error("kit.unavailable", "Web search is not available here.");
        };
        let (sites, admitted) = self.kit.with(&cx.session, |s| {
            (s.open.sites.clone(), s.window.admit("search", cx.now))
        });
        if let Err(wait) = admitted {
            let msg = format!("10 searches in the last minute. Wait {wait} s.");
            return ToolDone::error(web_errors::RATE_LIMITED, &msg);
        }
        let max = match sites.any() {
            true => MAX_RESULTS + 5,
            false => MAX_RESULTS,
        };
        let found = match provider.search_recent(&cx.app, query, max, recent).await {
            Ok(f) => f,
            Err(e) => return fail(e, cap),
        };
        let (hits, dropped) = kept(found.hits, &sites);
        let mut meta = vec![
            ("scope", Value::from("search")),
            ("backend", Value::from("host")),
            ("query", Value::from(query)),
            ("results", Value::from(hits.len() as u64)),
        ];
        if let Some(r) = recent {
            meta.push(("recent", Value::from(r.name())));
        }
        meta.push(("recent_applied", Value::from(found.recent_applied)));
        let notes = match dropped {
            0 => String::new(),
            1 => "1 result from a blocked site was left out.\n".to_owned(),
            n => format!("{n} results from blocked sites were left out.\n"),
        };
        let shown = clip(query, cap / 4);
        let mut out = match (hits.is_empty(), dropped > 0 && sites.narrowed()) {
            (true, true) => format!("No results from allowed sites for \"{shown}\".\n"),
            (true, false) if notes.is_empty() => {
                format!("No results for \"{shown}\". Try other words.")
            }
            (true, false) => format!("No results for \"{shown}\". Try other words.\n"),
            _ => String::new(),
        };
        // Each result gets an equal share of the cap.
        let share = (cap - 16 - notes.len()) / hits.len().max(1) - 16;
        for (i, h) in hits.iter().enumerate() {
            out.push_str(&printed(i, h, share));
        }
        out.push_str(&notes);
        let mut done = ToolDone::ok(clip(&out, cap));
        done.meta = Some(Value::object(meta));
        done
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `save_url`: the address judged as `read_url` judges it, and the path
//! as the files kit resolves a new file, both before anyone is asked; the
//! call acts on the folder the file goes to and asks every time. The run
//! counts the request, checks the address and has the service stream the
//! body into the new file. The harness holds no byte of it.

use super::*;
use crate::web::text::size_words;
use harness_core::kits::files_errors;

/// What a card shows of the size limit.
const LIMIT: &str = "50 MiB";

impl WebTool {
    pub(super) async fn resolve_save(
        &self,
        input: &Value,
        cx: &ToolCtx,
    ) -> Result<(Access, Resolved), WebError> {
        let (url, path) = (text(input, "url"), text(input, "path"));
        if url.is_empty() || path.is_empty() {
            return Err(bad_input("save_url needs `url` and `path`."));
        }
        let parsed = self.kit.screened(&cx.session, url)?;
        let Some(fs) = &self.kit.files else {
            return Err(WebError::new(
                "kit.unavailable",
                "Saving files is not available here.",
            ));
        };
        let files = |e: crate::files::FsError| WebError::new(e.code, e.message);
        let place = crate::files::resolve(&cx.app, &fs.linked(&cx.app), path).map_err(files)?;
        if place.read_only {
            return Err(WebError::new(
                files_errors::READ_ONLY,
                format!("{} is linked for reading only.", place.label),
            ));
        }
        if place.protected() {
            return Err(WebError::new(
                files_errors::PROTECTED,
                format!("{} is not changed by these tools.", place.logical()),
            ));
        }
        if fs.stat(&place).await.map_err(files)?.is_some() {
            return Err(WebError::new(
                files_errors::EXISTS,
                format!("{} exists already. Give a new file name.", place.logical()),
            ));
        }
        // The host checks the folder; the fetch needs the web grant too.
        if let Some(g) = &self.kit.grants {
            let effect = Effect::IngestsUntrustedContent;
            let answer = g.check(&cx.app, &cx.session, &effect, &web_scope("pages"));
            if let harness_core::access::GrantAnswer::Deny(reason) = answer {
                return Err(WebError::new("kit.no_access", reason));
            }
        }
        let preview = vec![
            item("Address", parsed.url.as_str()),
            item("Folder", place.label.as_str()),
            item("File name", place.name()),
            item("Limit", LIMIT),
        ];
        let access = access_on(place.scope(), preview);
        let resolved = Resolved::Save {
            app: cx.app.clone(),
            chosen: self.kit.chosen(&cx.session, &parsed.url),
            url: parsed.url,
            place,
        };
        Ok((access, resolved))
    }

    pub(super) async fn save(
        &self,
        cx: &ToolCtx,
        url: &str,
        chosen: Chosen,
        place: &Place,
    ) -> ToolDone {
        let cap = cap(cx);
        let host = parse(url).map(|p| p.host).unwrap_or_default();
        let (sites, admitted) = self.kit.with(&cx.session, |s| {
            (s.open.sites.clone(), s.window.admit(&host, cx.now))
        });
        if let Err(wait) = admitted {
            let msg = format!("10 requests to {host} in the last minute. Wait {wait} s.");
            return ToolDone::error(web_errors::RATE_LIMITED, &msg);
        }
        let saved = async {
            let at = self.kit.egress.check(&cx.app, url).await?;
            self.kit.egress.save(&at, chosen, &sites, place).await
        };
        let saved = match saved.await {
            Ok(s) => s,
            Err(e) => return fail(e, cap),
        };
        let out = format!(
            "Saved {} ({}, {}) to {}.",
            place.name(),
            size_words(saved.bytes),
            saved.content_type,
            place.logical()
        );
        let mut done = ToolDone::ok(clip(&out, cap));
        done.meta = Some(Value::object([
            ("scope", Value::from("pages")),
            ("backend", Value::from(self.kit.egress.backend())),
            ("address", Value::from(saved.url.as_str())),
            ("path", Value::from(place.logical())),
            ("bytes", Value::from(saved.bytes)),
            ("content_type", Value::from(saved.content_type.as_str())),
        ]));
        done
    }
}

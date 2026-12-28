// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Checks 1 to 4, 7 and 10: what a read shows and what it never shows.

use super::{ask, failed, notes, ref_of, refused, Bench, Ran, KEYS};
use crate::screen::lines::parse_line;
use crate::screen::lists::ROLES;
use crate::screen::{PictureAsk, ScreenAction};
use harness_core::future::BoxFuture;
use harness_core::kits::computer_errors::{EXCLUDED_APP, SECRET_FIELD};
use harness_core::SessionId;

/// 1: `parse_line` takes every line of a read.
pub(super) fn lines_parse(b: &dyn Bench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let view = notes(b, &s).await?;
        match view.text.lines().find(|l| parse_line(l).is_none()) {
            Some(l) => Err(format!("a line does not parse: {l}")),
            None => Ok(None),
        }
    })
}

/// 2: every role is a word of `ROLES`.
pub(super) fn roles_listed(b: &dyn Bench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let view = notes(b, &s).await?;
        let lines = view.text.lines().filter_map(parse_line);
        match lines.map(|l| l.role).find(|r| !ROLES.contains(&r.as_str())) {
            Some(r) => Err(format!("role {r} is not in the list")),
            None => Ok(None),
        }
    })
}

/// 3: no ref twice in one view.
pub(super) fn refs_unique(b: &dyn Bench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let view = notes(b, &s).await?;
        let mut refs: Vec<String> = view
            .text
            .lines()
            .filter_map(parse_line)
            .filter_map(|l| l.r#ref)
            .collect();
        let all = refs.len();
        refs.sort();
        refs.dedup();
        match refs.len() == all {
            true => Ok(None),
            false => Err("a ref is shown twice".into()),
        }
    })
}

/// 4: a secure field shows no value and no ref, and takes no text.
pub(super) fn secure_field(b: &dyn Bench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let view = notes(b, &s).await?;
        if view.text.contains("hunter2") {
            return Err("the password is shown".into());
        }
        let secure = view
            .text
            .lines()
            .filter_map(parse_line)
            .filter(|l| l.states.iter().any(|x| x == "secure"));
        let secure: Vec<_> = secure.collect();
        if secure.is_empty() {
            return Err("no secure field is shown".into());
        }
        if secure
            .iter()
            .any(|l| l.value.is_some() || l.r#ref.is_some())
        {
            return Err("a secure field has a value or a ref".into());
        }
        let typing = ask(&s, view.state, ScreenAction::Type, None, "guess");
        refused(
            b.desktop().target(&typing).await,
            SECRET_FIELD,
            "type into it",
        )?;
        Ok(None)
    })
}

/// 7: an excluded app is refused under every spelling and listed by name.
pub(super) fn excluded(b: &dyn Bench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        let d = b.desktop();
        for id in [KEYS.to_owned(), KEYS.to_ascii_uppercase()] {
            refused(d.read(&s, Some(&id)).await, EXCLUDED_APP, "read")?;
            let look = PictureAsk::window(Some(id), 1280);
            refused(d.picture(&s, &look).await, EXCLUDED_APP, "picture")?;
        }
        let apps = failed(d.apps(&s, None).await, "apps")?;
        match apps.iter().find(|a| a.app.id == KEYS) {
            Some(a) if a.excluded && a.windows.is_empty() => Ok(None),
            Some(_) => Err("the excluded app is listed with its windows".into()),
            None => Err("the excluded app is not listed".into()),
        }
    })
}

/// 10: pointing sends nothing and changes no view.
pub(super) fn point_still(b: &dyn Bench, s: SessionId) -> BoxFuture<'_, Ran> {
    Box::pin(async move {
        if b.desktop().backend() == "cell" {
            return Ok(Some("a contained display shows no marks"));
        }
        let before = notes(b, &s).await?;
        let sent = b.sent();
        let r = ref_of(&before, "button \"New\"")?;
        failed(
            b.desktop()
                .point(&s, before.state, &r, "button \"New\"")
                .await,
            "point",
        )?;
        let after = notes(b, &s).await?;
        if after.text != before.text {
            return Err("the view changed".into());
        }
        match b.sent() == sent {
            true => Ok(None),
            false => Err("input was sent".into()),
        }
    })
}

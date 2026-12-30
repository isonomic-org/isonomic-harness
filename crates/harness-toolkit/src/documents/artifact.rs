// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `artifact_write`: a titled document of the session, kept in the
//! artifact store. Every check comes before the store is called; the
//! store's event is logged by the loop.

use super::ledger::Ledger;
use super::DocError;
use crate::placed::field;
use crate::services::ArtifactStore;
use harness_core::access::{Access, PreviewItem, Scope};
use harness_core::attach::size_text;
use harness_core::future::{ready, BoxFuture};
use harness_core::kits::documents::{media_type_of, ARTIFACTS_SCOPE};
use harness_core::kits::{documents_errors as code, DOCUMENTS_SPECS};
use harness_core::offer::KitMember;
use harness_core::*;
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

/// The longest title, in characters.
const TITLE_MAX: usize = 80;
/// The largest text, in bytes.
const TEXT_MAX: u64 = 256 << 10;
/// Artifacts a session may have.
const ARTIFACTS_A_SESSION: usize = 32;
/// Versions an artifact may have.
const VERSIONS_MAX: u32 = 50;

/// `artifact_write`.
pub(super) struct ArtifactTool {
    store: Arc<dyn ArtifactStore>,
    ledger: Arc<Ledger>,
}

/// What a call asks for, checked.
struct Write<'a> {
    title: &'a str,
    media_type: &'static str,
    text: &'a str,
    artifact: Option<ArtifactId>,
}

impl ArtifactTool {
    pub(super) fn new(store: Arc<dyn ArtifactStore>, ledger: Arc<Ledger>) -> Self {
        Self { store, ledger }
    }

    fn checked<'a>(&self, input: &'a Value, session: &SessionId) -> Result<Write<'a>, DocError> {
        let media_type = media_type_of(field(input, "kind")).map_err(|_| {
            DocError::new(
                code::BAD_KIND,
                "kind must be markdown, text, csv, html or svg",
            )
        })?;
        let title = field(input, "title");
        if !(1..=TITLE_MAX).contains(&title.chars().count()) {
            let m = format!("title must be 1 to {TITLE_MAX} characters");
            return Err(DocError::new(code::BAD_INPUT, m));
        }
        let text = input.get("text").and_then(Value::as_str).unwrap_or("");
        let bytes = text.len() as u64;
        if bytes > TEXT_MAX {
            let m = format!(
                "text is {}; the limit is {}",
                size_text(bytes),
                size_text(TEXT_MAX)
            );
            return Err(DocError::new(code::TOO_LARGE, m));
        }
        let artifact = match field(input, "artifact") {
            "" => None,
            id => Some(ArtifactId::from(id)),
        };
        match &artifact {
            Some(id) => self.may_update(session, id, media_type)?,
            None if self.ledger.artifacts(session) >= ARTIFACTS_A_SESSION => {
                let m =
                    format!("this session has {ARTIFACTS_A_SESSION} documents; update one of them");
                return Err(DocError::new(code::TOO_MANY, m));
            }
            None => {}
        }
        Ok(Write {
            title,
            media_type,
            text,
            artifact,
        })
    }

    /// An update names an artifact of the session, of the same kind, with
    /// room for one more version.
    fn may_update(
        &self,
        session: &SessionId,
        id: &ArtifactId,
        media_type: &str,
    ) -> Result<(), DocError> {
        let Some(kept) = self.ledger.artifact(session, id) else {
            let m = format!("no document {id} in this session");
            return Err(DocError::new(code::BAD_INPUT, m));
        };
        if kept.media_type != media_type {
            let kind = kind_of(&kept.media_type);
            let m = format!("{id} is {kind}; a version cannot change kind");
            return Err(DocError::new(code::KIND_CHANGED, m));
        }
        if kept.versions >= VERSIONS_MAX {
            let m = format!("{id} has {VERSIONS_MAX} versions; start a new document");
            return Err(DocError::new(code::TOO_MANY, m));
        }
        Ok(())
    }

    async fn run(&self, input: &Value, cx: &ToolCtx) -> Result<ToolDone, DocError> {
        let w = self.checked(input, &cx.session)?;
        let bytes = w.text.as_bytes().to_vec();
        let put = self
            .store
            .put(&cx.session, w.artifact, w.title, w.media_type, bytes);
        let event = put
            .await
            .map_err(|_| DocError::new(code::NO_STORE, "the document could not be saved"))?;
        self.ledger.written(&cx.session, &event);
        let text = format!(
            "Saved {} version {} ({})",
            event.artifact,
            event.version,
            size_text(w.text.len() as u64)
        );
        let mut done = ToolDone::ok(text);
        done.artifacts.push(event);
        Ok(done)
    }
}

/// The kind a media type was written as.
fn kind_of(media_type: &str) -> &'static str {
    const KINDS: [&str; 5] = ["markdown", "text", "csv", "html", "svg"];
    let found = KINDS.iter().find(|k| media_type_of(k) == Ok(media_type));
    found.copied().unwrap_or("text")
}

impl Tool for ArtifactTool {
    fn spec(&self) -> ToolSpec {
        DOCUMENTS_SPECS[1].tool_spec()
    }

    fn kit(&self) -> Option<KitMember> {
        Some(DOCUMENTS_SPECS[1].member())
    }

    /// The session's own store: no grant is needed and nothing is asked.
    fn access<'a>(
        &'a self,
        input: &'a Value,
        _cx: &'a ToolCtx,
    ) -> Option<BoxFuture<'a, Result<Access, ToolDone>>> {
        Some(ready(Ok(Access {
            sensitive: false,
            scope: Scope {
                kind: ScopeKind::Session,
                id: ARTIFACTS_SCOPE.into(),
                label: "This conversation's documents".into(),
            },
            preview: vec![PreviewItem::new("Title", field(input, "title"))],
            reversible: true,
            remember: Remember::Once,
            confined: false,
            effects: None,
            also: Vec::new(),
            adds: Vec::new(),
        })))
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let done = self.run(input, cx).await;
            let done = done.unwrap_or_else(|e| ToolDone::error(e.code, &e.message));
            ToolOutput::Done(done)
        })
    }
}

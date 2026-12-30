// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `export_session` (rule MEM-22): a session as a Markdown transcript, or
//! its log as JSON lines, for the person to keep. The harness writes no
//! file; the text stays in the caller's hands. Memory is not part of a
//! transcript: context records are left out, so no memory's text is. A
//! log keeps the `memory_write` calls, less the text of each memory the
//! store no longer keeps (`harness_log::export::redact`).

use crate::host::Host;
use crate::types::*;
use crate::types_memory::{ExportFormat, Exported};
use harness_core::future::BoxFuture;
use harness_core::memory::Resolved;
use harness_core::*;
use harness_log::export::{markdown, redact, ExportOptions};

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

impl Host {
    /// Export a session the caller sees, with the ids of its delegated
    /// tasks, which are exported one by one.
    pub fn export_session(
        &self,
        caller: &Caller,
        id: &SessionId,
        format: ExportFormat,
    ) -> Fut<'_, Exported> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            let meta = me.deps.store.get_meta(&id).await?;
            let meta = meta.filter(|m| caller.scope.sees(&m.app));
            let meta = meta.ok_or(HostError::NotFound)?;
            let events = me.history(&meta).await?;
            let (media_type, text) = match format {
                ExportFormat::Log => {
                    let events = for_export(&events, me.recall.as_deref()).await;
                    let mut out = String::new();
                    for e in &events {
                        let line = serde_json::to_string(e)
                            .map_err(|e| HostError::InvalidInput(e.to_string()))?;
                        out.push_str(&line);
                        out.push('\n');
                    }
                    ("application/jsonl", out)
                }
                f => {
                    let options = ExportOptions {
                        tools_full: f == ExportFormat::MarkdownWithTools,
                        context: false,
                    };
                    let withheld = |_: &MemoryRef| Resolved::Withheld;
                    let text = markdown(&events, meta.title.as_deref(), &withheld, &options);
                    ("text/markdown", text)
                }
            };
            let mut children = Vec::new();
            let rows = harness_log::all_meta(&*me.deps.store, Some(&meta.app)).await?;
            for row in rows.iter().filter(|r| r.class != SessionClass::Interactive) {
                let first = me.deps.store.read(&row.id, 0, 1).await?;
                let parent = first.first().and_then(|e| match &e.event {
                    Event::SessionStart(s) => s.parent.as_ref().map(|p| p.session.clone()),
                    _ => None,
                });
                if parent.as_ref() == Some(&id) {
                    children.push(row.id.clone());
                }
            }
            Ok(Exported {
                media_type,
                text,
                children,
            })
        })
    }
}

// A log can outlive the host that wrote it. Without a memory store we
// cannot confirm that any recorded write is still kept.
async fn for_export(
    events: &[SessionEvent],
    recall: Option<&crate::recall::Recall>,
) -> Vec<SessionEvent> {
    let mut hidden = std::collections::BTreeSet::new();
    for (call, r) in redact::written(events) {
        if let Some(recall) = recall {
            if recall.store().get(&r).await.is_some() {
                continue;
            }
        }
        hidden.insert(call);
    }
    // A duplicate result names only the memory, not the revision. The
    // same ID can still exist after the matching revision has expired.
    let duplicates = redact::kept(events);
    for e in events {
        let Event::ToolCall(call) = &e.event else {
            continue;
        };
        let Some(id) = duplicates.get(&call.call) else {
            continue;
        };
        let text = call.input.get("text").and_then(Value::as_str);
        if let (Some(recall), Some(raw)) = (recall, text) {
            let body = harness_memory::ops::one_line(raw);
            let kept = recall.store().revisions(id).await;
            if kept.iter().any(|m| m.text == body) {
                continue;
            }
        }
        hidden.insert(call.call.clone());
    }
    redact::without_write_text(events, &hidden)
}

#[cfg(test)]
mod tests {
    use super::*;
    use harness_testkit::fixtures;

    #[test]
    fn log_without_a_memory_store_withholds_recorded_writes() {
        let events = fixtures::by_name("memory-forget").unwrap().events;
        let session = &events[0].session;
        let same = |e: &&SessionEvent| &e.session == session;
        let log: Vec<_> = events.iter().filter(same).cloned().collect();
        assert_eq!(redact::written(&log).len(), 2);
        let exported = crate::MemoryHost::new().block_on(for_export(&log, None));
        let text = serde_json::to_string(&exported).unwrap();
        assert!(text.contains("[memory deleted]"));
        assert!(!text.contains("Has two cats."));
        assert!(!text.contains("Plays chess on Sundays."));
    }
}

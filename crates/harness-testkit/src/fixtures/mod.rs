// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The recorded session fixtures.
//!
//! | Fixture | Contents |
//! | --- | --- |
//! | chat-basic | Three prompts, streaming, reasoning, a model title, edit and regenerate forks, a stop then continue, a refusal |
//! | tool-heavy | Parallel tool calls, a transient retry, a failed tool, a long result, an artifact created then updated, a heuristic title |
//! | approval | An outward action approved, one denied, an ambiguous answer denied, an ask-user question answered |
//! | autonomous-run | Two scheduled wakes, compaction (trim and summary), a delegated child, a budget stop |
//! | long-thread | 10,000 events |
//! | client-gone | A client tool whose app disconnects: awaiting client, timeout, resume |
//! | display | Each starter display widget shown, a table retried, a chart that falls back, an unknown widget |
//! | components | An app's offered components and catalog, a fourth display call in a turn shown as text, a third ask refused |
//! | asks | `ask_user` four ways, each listed ask widget answered, a form retried, one asked in words, an ask kept across a disconnect, a timeout, moved on, an unreadable answer |
//! | kits-offer | For each profile, model and set of grants, the exact kit tools offered |
//! | kits-files-read | The files kit's read tools: listings, a paged read, searches, refusals as results |
//! | kits-files-write | The files kit's changing tools: approved for the session, another folder asks, an irreversible change offers once, a denial |
//! | kits-shell | The shell kit: every command asks once only, a marked command denied, a process read and stopped, a command stopped by the person |
//! | kits-web | The web kit: a search and a page read run, private addresses refused, both ask once under the three-flag rule |
//! | kits-browser | The browser kit: open and read run, an action allowed for the session on its site, another site asks again |
//! | skills-basic | A skill catalog, a load, a paged load, a file, a skill whose kit is not offered, a search, a refused save |
//! | memory | A memory saved on the person's words, carried by a later session's context, then forgotten |
//! | memory-context | A block of two entries placed once; a save in a later turn adds no block |
//! | memory-forget | A block of two entries; a search lists them as references; one is forgotten |
//! | session-search-this | A word a summary compaction removed, read back from the session's own log |
//! | summary-prefix | Long results trimmed over the budget, a summary step on the conversation's prefix carrying the person's messages, two summaries not kept, so the guard is on |
//! | faults-model | Model faults as the loop logs them: a stream closed after partial text, retries, a call whose input is not JSON, a turn failed after three server errors, a reply cut at its limit |
//! | retry-overflow | A retry that waits the time the model server asked for, then two requests too long for the model's context, each answered by a trim on a shrunk window and a new step |
//! | wrap-up | A turn that spends its step limit on calls: the notice, a closing answer whose call is refused, and the notice in the next turn's history |
//! | compact-request | Twelve turns under the budget, then a compaction the person asked for before the next reply |
//! | dictation | Dictations typed, refused, thrown away, empty and interrupted, a spoken message inside a chat's turn, and a meeting (revision 3) |
//! | tools-contract | A shell result whose meta holds an exit code, which no model request carries |
//! | tools-coerce | A call whose input is coerced to its schema and logged as the model wrote it, and a tool name repaired |
//! | tools-find | Tools left out by bytes named in the system text, found and run through find_tool, with one tool list |
//! | files-guard | A whole rewrite allowed by a full read the log shows |
//! | files-attachment | A 10,000-byte attachment named in the request and read in two pages from `Attachments` |
//! | reply-cut | A reply saved while it streams, one sealed from its save after a kill, a continue that extends it (revision 7) |
//! | lists | A to-do list added to, started and checked off; a plan recorded and an empty one refused |
//! | lists-compacted | Thirteen turns with one open item: a summary that keeps the `Open items:` block, and the stale list notice |
//! | rewind | A turn that wrote a file, then a rewind to before it: the fork and its `session.rewind` (revision 10) |
//! | delegate-basic | A parent that hands a search to a helper and answers from its report (revision 10) |
//! | delegate-child | That helper: a delegated session that reads two files and reports, given only its task |
//! | media-attach-image | A picture sent with its recognised text: the request holds its one line, no pixels (revision 11) |
//! | documents-artifact | A titled document written, then its second version, with no folder linked, and a rating of the last reply (revision 11) |
//! | senses-screen | The computer kit: a read, a click and a batch each allowed, a blocked key refused unasked, a wait, a denial, a stop by the person and the latch (revision 4: framed) |
//! | senses-picture | Pictures of a window and of a region, a click at a point of a picture, a picture the same as before, for a model that reads no images |
//! | senses-picture-vision | The same session for a model that reads images: its reply steps say so (revision 12) |
//! | senses-glance | The screen in the context on ask: a cut part with a hidden key, the same screen in two lines, a View's input left without it, a glance that timed out, a screen watch of five glances (revision 13) |
//! | senses-meeting | A meeting of the microphone and a call app's sound with a lost second and a pause, stopped with notes: one capture turn whose reply only sums it up (revision 14) |
//! | senses-dictation | A dictation cleaned up by the rules and typed into a text area whose cursor could not be read, and one whose text the person removed (revision 15) |
//! | senses-dictation-polish | A dictation whose replacement is masked from the clean-up model and put back, and one whose clean-up reply is too long so the rules' text is typed: two fresh clean-up turns (revision 15) |
//! | kits-shell-input | The shell kit with input: a prompt answered, a notice of a process that ended, a password left to the person, a stop by the person, a cut result kept (revision 5) |

mod approval;
mod asks;
mod asks_script;
mod autonomous_run;
mod browser_control;
mod browser_views;
mod chat_basic;
mod client_gone;
mod compact_request;
mod components;
mod delegate;
mod dictation;
mod display;
mod documents_artifact;
mod faults_model;
pub mod files_attachment;
pub mod files_guard;
mod kits_browser;
pub mod kits_files;
mod kits_files_read;
mod kits_files_write;
mod kits_offer;
pub mod kits_shell;
mod kits_shell_input;
pub mod kits_web;
mod lists;
mod lists_compacted;
mod long_thread;
mod media_attach_image;
pub mod memory;
pub mod memory_block;
mod reply_cut;
mod retry_overflow;
mod rewind;
mod script;
pub mod senses_dictation;
mod senses_glance;
mod senses_meeting;
mod senses_picture;
mod senses_screen;
pub mod session_search;
pub mod skills_basic;
mod summary_prefix;
mod take;
mod tool_heavy;
mod tools_coerce;
mod tools_contract;
pub mod tools_find;
pub mod web_chosen;
mod wrap_up;

use harness_core::*;

/// A recorded fixture.
#[derive(Clone, Debug)]
pub struct Fixture {
    /// Its name, which is also its file stem.
    pub name: &'static str,
    /// Whether its JSONL is committed (long-thread is generated on demand).
    pub committed: bool,
    /// Its events, in persistence order.
    pub events: Vec<SessionEvent>,
}

impl Fixture {
    /// The fixture as a JSONL generation: header line, then one event per line.
    pub fn jsonl(&self) -> String {
        to_jsonl(&self.events)
    }

    /// How many sessions it holds.
    pub fn sessions(&self) -> usize {
        let mut ids: Vec<&SessionId> = self.events.iter().map(|e| &e.session).collect();
        ids.sort();
        ids.dedup();
        ids.len()
    }
}

/// Every fixture, in manifest order.
pub fn all() -> Vec<Fixture> {
    vec![
        chat_basic(),
        tool_heavy(),
        approval(),
        autonomous_run(),
        long_thread(),
        client_gone(),
        display(),
        asks(),
        components(),
        kits_offer(),
        kits_files_read(),
        kits_files_write(),
        skills_basic(),
        kits_shell(),
        kits_web(),
        kits_browser(),
        memory(),
        faults_model(),
        summary_prefix(),
        retry_overflow(),
        wrap_up(),
        compact_request(),
        dictation(),
        tools_contract(),
        tools_coerce(),
        tools_find(),
        kits_shell_input(),
        files_guard(),
        files_attachment(),
        reply_cut(),
        web_chosen(),
        browser_control(),
        browser_views(),
        memory_context(),
        memory_forget(),
        session_search_this(),
        lists(),
        lists_compacted(),
        rewind(),
        delegate_basic(),
        delegate_child(),
        media_attach_image(),
        documents_artifact(),
        senses_screen(),
        senses_picture(),
        senses_picture_vision(),
        senses_glance(),
        senses_meeting(),
        senses_dictation(),
        senses_dictation_polish(),
    ]
}

/// reply-cut.
pub fn reply_cut() -> Fixture {
    Fixture {
        name: "reply-cut",
        committed: true,
        events: reply_cut::record(),
    }
}

/// files-guard.
pub fn files_guard() -> Fixture {
    Fixture {
        name: "files-guard",
        committed: true,
        events: files_guard::record(),
    }
}

/// files-attachment.
pub fn files_attachment() -> Fixture {
    Fixture {
        name: "files-attachment",
        committed: true,
        events: files_attachment::record(),
    }
}

/// kits-shell-input.
pub fn kits_shell_input() -> Fixture {
    Fixture {
        name: "kits-shell-input",
        committed: true,
        events: kits_shell_input::record(),
    }
}

/// tools-contract.
pub fn tools_contract() -> Fixture {
    Fixture {
        name: "tools-contract",
        committed: true,
        events: tools_contract::record(),
    }
}

/// tools-coerce.
pub fn tools_coerce() -> Fixture {
    Fixture {
        name: "tools-coerce",
        committed: true,
        events: tools_coerce::record(),
    }
}

/// tools-find.
pub fn tools_find() -> Fixture {
    Fixture {
        name: "tools-find",
        committed: true,
        events: tools_find::record(),
    }
}

/// dictation.
pub fn dictation() -> Fixture {
    Fixture {
        name: "dictation",
        committed: true,
        events: dictation::record(),
    }
}

/// kits-files-read.
pub fn kits_files_read() -> Fixture {
    Fixture {
        name: "kits-files-read",
        committed: true,
        events: kits_files_read::record(),
    }
}

/// kits-files-write.
pub fn kits_files_write() -> Fixture {
    Fixture {
        name: "kits-files-write",
        committed: true,
        events: kits_files_write::record(),
    }
}

/// kits-shell.
pub fn kits_shell() -> Fixture {
    Fixture {
        name: "kits-shell",
        committed: true,
        events: kits_shell::record(),
    }
}

/// kits-web.
pub fn kits_web() -> Fixture {
    Fixture {
        name: "kits-web",
        committed: true,
        events: kits_web::record(),
    }
}

/// kits-browser.
pub fn kits_browser() -> Fixture {
    Fixture {
        name: "kits-browser",
        committed: true,
        events: kits_browser::record(),
    }
}

/// skills-basic.
pub fn skills_basic() -> Fixture {
    Fixture {
        name: "skills-basic",
        committed: true,
        events: skills_basic::record(),
    }
}

/// web-chosen.
pub fn web_chosen() -> Fixture {
    Fixture {
        name: "web-chosen",
        committed: true,
        events: web_chosen::record(),
    }
}

/// browser-control.
pub fn browser_control() -> Fixture {
    Fixture {
        name: "browser-control",
        committed: true,
        events: browser_control::record(),
    }
}

/// browser-views.
pub fn browser_views() -> Fixture {
    Fixture {
        name: "browser-views",
        committed: true,
        events: browser_views::record(),
    }
}

/// One fixture by name.
pub fn by_name(name: &str) -> Option<Fixture> {
    all().into_iter().find(|f| f.name == name)
}

/// chat-basic.
pub fn chat_basic() -> Fixture {
    Fixture {
        name: "chat-basic",
        committed: true,
        events: chat_basic::record(),
    }
}

/// tool-heavy.
pub fn tool_heavy() -> Fixture {
    Fixture {
        name: "tool-heavy",
        committed: true,
        events: tool_heavy::record(),
    }
}

/// approval.
pub fn approval() -> Fixture {
    Fixture {
        name: "approval",
        committed: true,
        events: approval::record(),
    }
}

/// autonomous-run.
pub fn autonomous_run() -> Fixture {
    Fixture {
        name: "autonomous-run",
        committed: true,
        events: autonomous_run::record(),
    }
}

/// long-thread: exactly 10,000 events.
pub fn long_thread() -> Fixture {
    Fixture {
        name: "long-thread",
        committed: false,
        events: long_thread::record(),
    }
}

/// display.
pub fn display() -> Fixture {
    Fixture {
        name: "display",
        committed: true,
        events: display::record(),
    }
}

/// memory.
pub fn memory() -> Fixture {
    Fixture {
        name: "memory",
        committed: true,
        events: memory::record(),
    }
}

/// memory-context.
pub fn memory_context() -> Fixture {
    Fixture {
        name: "memory-context",
        committed: true,
        events: memory_block::context(),
    }
}

/// memory-forget.
pub fn memory_forget() -> Fixture {
    Fixture {
        name: "memory-forget",
        committed: true,
        events: memory_block::forget(),
    }
}

/// session-search-this.
pub fn session_search_this() -> Fixture {
    Fixture {
        name: "session-search-this",
        committed: true,
        events: session_search::record(),
    }
}

/// faults-model.
pub fn faults_model() -> Fixture {
    Fixture {
        name: "faults-model",
        committed: true,
        events: faults_model::record(),
    }
}

/// retry-overflow.
pub fn retry_overflow() -> Fixture {
    Fixture {
        name: "retry-overflow",
        committed: true,
        events: retry_overflow::record(),
    }
}

/// lists.
pub fn lists() -> Fixture {
    Fixture {
        name: "lists",
        committed: true,
        events: lists::record(),
    }
}

/// lists-compacted.
pub fn lists_compacted() -> Fixture {
    Fixture {
        name: "lists-compacted",
        committed: true,
        events: lists_compacted::record(),
    }
}

/// rewind.
pub fn rewind() -> Fixture {
    Fixture {
        name: "rewind",
        committed: true,
        events: rewind::record(),
    }
}

/// delegate-basic.
pub fn delegate_basic() -> Fixture {
    Fixture {
        name: "delegate-basic",
        committed: true,
        events: delegate::record().0,
    }
}

/// media-attach-image.
pub fn media_attach_image() -> Fixture {
    Fixture {
        name: "media-attach-image",
        committed: true,
        events: media_attach_image::record(),
    }
}

/// documents-artifact.
pub fn documents_artifact() -> Fixture {
    Fixture {
        name: "documents-artifact",
        committed: true,
        events: documents_artifact::record(),
    }
}

/// senses-screen.
pub fn senses_screen() -> Fixture {
    Fixture {
        name: "senses-screen",
        committed: true,
        events: senses_screen::record(),
    }
}

/// senses-picture.
pub fn senses_picture() -> Fixture {
    Fixture {
        name: "senses-picture",
        committed: true,
        events: senses_picture::record(false),
    }
}

/// senses-glance.
pub fn senses_glance() -> Fixture {
    Fixture {
        name: "senses-glance",
        committed: true,
        events: senses_glance::record(),
    }
}

/// senses-meeting.
pub fn senses_meeting() -> Fixture {
    Fixture {
        name: "senses-meeting",
        committed: true,
        events: senses_meeting::record(),
    }
}

/// senses-dictation.
pub fn senses_dictation() -> Fixture {
    Fixture {
        name: "senses-dictation",
        committed: true,
        events: senses_dictation::record(),
    }
}

/// senses-dictation-polish.
pub fn senses_dictation_polish() -> Fixture {
    Fixture {
        name: "senses-dictation-polish",
        committed: true,
        events: senses_dictation::record_polish(),
    }
}

/// The text the meeting of `senses-meeting` hands its capture turn.
pub const MEETING_TURN_TEXT: &str = senses_meeting::TURN_TEXT;

/// senses-picture-vision.
pub fn senses_picture_vision() -> Fixture {
    Fixture {
        name: "senses-picture-vision",
        committed: true,
        events: senses_picture::record(true),
    }
}

/// delegate-child.
pub fn delegate_child() -> Fixture {
    Fixture {
        name: "delegate-child",
        committed: true,
        events: delegate::record().1,
    }
}

/// wrap-up.
pub fn wrap_up() -> Fixture {
    Fixture {
        name: "wrap-up",
        committed: true,
        events: wrap_up::record(),
    }
}

/// compact-request.
pub fn compact_request() -> Fixture {
    Fixture {
        name: "compact-request",
        committed: true,
        events: compact_request::record(),
    }
}

/// summary-prefix.
pub fn summary_prefix() -> Fixture {
    Fixture {
        name: "summary-prefix",
        committed: true,
        events: summary_prefix::record(),
    }
}

/// asks.
pub fn asks() -> Fixture {
    Fixture {
        name: "asks",
        committed: true,
        events: asks::record(),
    }
}

/// components.
pub fn components() -> Fixture {
    Fixture {
        name: "components",
        committed: true,
        events: components::record(),
    }
}

/// kits-offer.
pub fn kits_offer() -> Fixture {
    Fixture {
        name: "kits-offer",
        committed: true,
        events: kits_offer::record(),
    }
}

/// client-gone.
pub fn client_gone() -> Fixture {
    Fixture {
        name: "client-gone",
        committed: true,
        events: client_gone::record(),
    }
}

/// Events as a JSONL generation, under the header
/// [`LogHeader::for_events`] gives them.
pub fn to_jsonl(events: &[SessionEvent]) -> String {
    let header = LogHeader::for_events(events);
    let mut out = serde_json::to_string(&header).expect("header serializes");
    out.push('\n');
    for event in events {
        out.push_str(&serde_json::to_string(event).expect("event serializes"));
        out.push('\n');
    }
    out
}

/// `fixtures/MANIFEST.json` for these fixtures.
pub fn manifest(fixtures: &[Fixture]) -> String {
    let entries: Vec<serde_json::Value> = fixtures
        .iter()
        .map(|f| {
            let text = f.jsonl();
            serde_json::json!({
                "name": f.name,
                "file": format!("{}.jsonl", f.name),
                "committed": f.committed,
                "sessions": f.sessions(),
                "events": f.events.len(),
                "bytes": text.len(),
                "fnv1a64": crate::digest(text.as_bytes()),
            })
        })
        .collect();
    // The highest revision a fixture's header names, not the build's.
    let revision = (fixtures.iter())
        .map(|f| LogHeader::for_events(&f.events).revision)
        .max()
        .unwrap_or(1);
    let doc = serde_json::json!({
        "format": LOG_FORMAT,
        "version": SCHEMA_VERSION,
        "revision": revision,
        "generator": "cargo xtask fixtures",
        "fixtures": entries,
    });
    let mut out = serde_json::to_string_pretty(&doc).expect("manifest serializes");
    out.push('\n');
    out
}

/// Shorthands for fixture scripts.
pub(crate) mod build;

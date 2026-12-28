// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`Deps`], what the engine supplies, and [`Deps::new`]: the required
//! services, everything optional absent.

use crate::traits::*;
use harness_core::Clock;
use harness_log::SessionStore;
use harness_tools::MemoryResults;
use std::sync::Arc;

/// Everything the engine supplies.
///
/// The fields `files`, `skills`, `web` and `exec` are deprecated (use
/// `kits`; they are removed in a later release): each stands for a kit
/// that `kits` now takes, and their kits come before those in `kits`.
#[derive(Clone)]
pub struct Deps {
    /// The event log and registry rows.
    pub store: Arc<dyn SessionStore>,
    /// Models.
    pub model: Arc<dyn ModelClient>,
    /// Client tool delivery.
    pub clients: Arc<dyn ClientToolChannel>,
    /// Tokens to callers.
    pub scopes: Arc<dyn ScopeResolver>,
    /// Attachments and artifacts.
    pub blobs: Arc<dyn BlobStore>,
    /// Background work.
    pub spawner: Arc<dyn Spawner>,
    /// Time.
    pub clock: Arc<dyn Clock>,
    /// Session work, with faults reported.
    pub executor: Arc<dyn Executor>,
    /// The person's locale.
    pub locale: Arc<dyn Locale>,
    /// Grants, for the tool kits (`docs/kits.md`); `None` offers no kit
    /// tool.
    pub grants: Option<Arc<dyn harness_toolkit::Grants>>,
    /// The kits (`docs/kits.md`): their tools, and what each keeps for a
    /// session. Each kit's tools are offered after the configuration's, in
    /// the kits' order.
    pub kits: Vec<Arc<dyn harness_tools::Kit>>,
    /// Where cut results are kept, for `result_read` (`docs/tools.md`).
    pub results: Arc<dyn harness_tools::ResultStore>,
    /// The person's linked folders, for the files kit; `None` registers no
    /// files tool.
    ///
    /// Deprecated: use `kits` (`harness_toolkit::FilesKit::new(fs)`);
    /// removed in a later release.
    #[deprecated(note = "register a kit")]
    pub files: Option<Arc<dyn harness_toolkit::files::FileSystem>>,
    /// The skill store (`docs/skills.md`); `None` offers no skills.
    ///
    /// Deprecated: use `kits` (`harness_skills::SkillsKit::new(store)`);
    /// removed in a later release.
    #[deprecated(note = "register a kit")]
    pub skills: Option<Arc<dyn harness_skills::SkillStore>>,
    /// The web and browser kits' services (`docs/kits-web.md`); each is
    /// optional.
    ///
    /// Deprecated: use `kits` (`harness_toolkit::WebKit` and
    /// `BrowserKit`); removed in a later release.
    #[deprecated(note = "register a kit")]
    pub web: crate::WebDeps,
    /// Where apps' presets are kept, so they outlast the host.
    pub presets: Arc<dyn crate::PresetStore>,
    /// Where commands run, for the shell kit (`docs/kits.md`); `None`
    /// registers no shell tool. The kit also needs `grants`.
    ///
    /// Deprecated: use `kits` (`harness_toolkit::ShellKit::new(exec,
    /// grants)`); removed in a later release.
    #[deprecated(note = "register a kit")]
    pub exec: Option<Arc<dyn harness_toolkit::shell::ExecBackend>>,
    /// Shows notifications on this device: the `notify` tool and the
    /// host's own notices (`docs/kits-documents.md`). `None` offers no
    /// `notify` and posts nothing.
    pub notifier: Option<Arc<dyn harness_toolkit::notify::Notifier>>,
    /// The screen the host glances at for a turn's context and watches
    /// (`docs/kits-senses.md`). `None`: the computer kit's desktop, if one
    /// is registered; with neither, every screen call is `unavailable`.
    pub desktop: Option<Arc<dyn harness_senses::screen::Desktop>>,
}

impl Deps {
    /// The required services; every optional one absent, no kit, an
    /// in-memory store for kept results and for apps' presets. Callers
    /// then set fields by name, so a new field does not break them.
    #[allow(clippy::too_many_arguments, deprecated)]
    pub fn new(
        store: Arc<dyn SessionStore>,
        model: Arc<dyn ModelClient>,
        clients: Arc<dyn ClientToolChannel>,
        scopes: Arc<dyn ScopeResolver>,
        blobs: Arc<dyn BlobStore>,
        spawner: Arc<dyn Spawner>,
        clock: Arc<dyn Clock>,
        executor: Arc<dyn Executor>,
        locale: Arc<dyn Locale>,
    ) -> Self {
        Self {
            store,
            model,
            clients,
            scopes,
            blobs,
            spawner,
            clock,
            executor,
            locale,
            grants: None,
            kits: Vec::new(),
            results: Arc::new(MemoryResults::new()),
            files: None,
            skills: None,
            web: Default::default(),
            presets: Arc::new(crate::presets::MemoryPresets::default()),
            exec: None,
            notifier: None,
            desktop: None,
        }
    }
}

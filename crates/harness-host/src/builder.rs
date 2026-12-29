// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`MemoryHost::builder`]: a `MemoryHost` with its kits, model, profile,
//! clock and configuration, and the older constructors made with it.

use crate::device_kits::DeviceServices;
use crate::exec::{InProcessExecutor, ManualClock, MemorySpawner};
use crate::host::{Deps, Host};
use crate::memory::{memory_config, watch_open, FixedLocale, MemoryBlobs, MemoryClients};
use crate::memory::{MemoryHost, ScriptedModel};
use crate::presets::MemoryPresets;
use crate::types::HostConfig;
use crate::user_actions::MemoryScopes;
use harness_core::Profile;
use harness_log::{MemoryStore, SessionStore};
use harness_memory::{FakeMemoryStore, MemoryKit};
use harness_toolkit::files::MemoryFs;
use harness_toolkit::shell::ExecBackend;
use harness_toolkit::{BrowserKit, FilesKit, MemoryGrants, ShellKit, WebKit};
use harness_tools::{Kit, ResultStore};
use std::sync::Arc;

/// The time a `MemoryHost` starts at: `2026-11-14T09:00Z`.
const START_MS: u64 = 1_794_646_800_000;

/// What a host is given in place of its memory store.
type Over = Box<dyn FnOnce(Arc<MemoryStore>) -> Arc<dyn SessionStore>>;

/// A `MemoryHost` to build. Everything not set is as
/// [`MemoryHost::new`] has it: [`memory_config`], a scripted model, a
/// manual clock at `2026-11-14T09:00Z`, no kits but the memory kit over a
/// new [`FakeMemoryStore`].
pub struct MemoryHostBuilder {
    cfg: HostConfig,
    profile: Option<Option<Profile>>,
    kits: Vec<Arc<dyn Kit>>,
    deny: Vec<String>,
    model: Option<Arc<ScriptedModel>>,
    clock: Option<Arc<ManualClock>>,
    grants: Arc<MemoryGrants>,
    memory: Option<Arc<FakeMemoryStore>>,
    store: Option<Arc<MemoryStore>>,
    over: Option<Over>,
    presets: Option<Arc<MemoryPresets>>,
    results: Option<Arc<dyn ResultStore>>,
    device: DeviceServices,
    notifier: Option<Arc<dyn harness_toolkit::notify::Notifier>>,
    desktop: Option<Arc<dyn harness_senses::screen::Desktop>>,
}

impl MemoryHost {
    /// A host to build: `.kit(k)`, `.model(m)`, `.profile(p)`,
    /// `.clock(c)`, `.config(cfg)`, then `.build()`.
    pub fn builder() -> MemoryHostBuilder {
        MemoryHostBuilder {
            cfg: memory_config(),
            profile: None,
            kits: Vec::new(),
            deny: Vec::new(),
            model: None,
            clock: None,
            grants: Arc::new(MemoryGrants::default()),
            memory: None,
            store: None,
            over: None,
            presets: None,
            results: None,
            device: DeviceServices::default(),
            notifier: None,
            desktop: None,
        }
    }

    /// A host at `2026-11-14T09:00Z`, with the toolkit and default limits.
    pub fn new() -> Self {
        Self::builder().build()
    }

    /// A host with a configuration.
    pub fn with(cfg: HostConfig) -> Self {
        Self::builder().config(cfg).build()
    }

    /// A host with a configuration and, when given, the files kit over a
    /// memory store.
    pub fn with_files(cfg: HostConfig, files: Option<Arc<MemoryFs>>) -> Self {
        Self::with_services(cfg, files, None)
    }

    /// A host with a configuration and, when given, the files kit over a
    /// memory store and skills from a skill store.
    pub fn with_services(
        cfg: HostConfig,
        files: Option<Arc<MemoryFs>>,
        skills: Option<Arc<dyn harness_skills::SkillStore>>,
    ) -> Self {
        Self::kits_of(cfg, files, skills, crate::WebDeps::default(), None)
    }

    /// A host with a configuration and, when given, the files kit, skills
    /// and the web and browser kits' services.
    pub fn with_web(
        cfg: HostConfig,
        files: Option<Arc<MemoryFs>>,
        skills: Option<Arc<dyn harness_skills::SkillStore>>,
        web: crate::WebDeps,
    ) -> Self {
        Self::kits_of(cfg, files, skills, web, None)
    }

    /// A host with a configuration and, when given, the files kit over a
    /// memory store, skills from a skill store and the shell kit over a
    /// command backend.
    pub fn with_backends(
        cfg: HostConfig,
        files: Option<Arc<MemoryFs>>,
        skills: Option<Arc<dyn harness_skills::SkillStore>>,
        exec: Option<Arc<dyn ExecBackend>>,
    ) -> Self {
        Self::kits_of(cfg, files, skills, crate::WebDeps::default(), exec)
    }

    /// The kits the constructors above are given, in the order the host
    /// always registered their tools: files, web, browser, shell, skills.
    fn kits_of(
        cfg: HostConfig,
        files: Option<Arc<MemoryFs>>,
        skills: Option<Arc<dyn harness_skills::SkillStore>>,
        web: crate::WebDeps,
        exec: Option<Arc<dyn ExecBackend>>,
    ) -> Self {
        let mut b = Self::builder().config(cfg);
        let saves = files
            .clone()
            .map(|f| f as Arc<dyn harness_toolkit::files::FileSystem>);
        if let Some(fs) = files {
            b = b.kit(FilesKit::new(fs));
        }
        b.deny = web.deny;
        if let Some(egress) = web.egress {
            let kit = WebKit::with_files(egress, web.search, saves, None);
            b = b.kit(kit);
        }
        if let Some(surface) = web.surface {
            b = b.kit(Arc::new(BrowserKit::new(surface)));
        }
        if let Some(exec) = exec {
            b = b.exec(exec);
        }
        if let Some(store) = skills {
            b = b.kit(harness_skills::SkillsKit::new(store));
        }
        b.build()
    }
}

impl MemoryHostBuilder {
    /// The host's configuration; [`memory_config`] unless set.
    pub fn config(mut self, cfg: HostConfig) -> Self {
        self.cfg = cfg;
        self
    }

    /// A kit, after the ones given before it.
    pub fn kit(mut self, kit: Arc<dyn Kit>) -> Self {
        self.kits.push(kit);
        self
    }

    /// Connected apps: the connectors kit over `service`, after the kits
    /// given before it.
    pub fn connections(self, service: Arc<dyn harness_toolkit::services::Connections>) -> Self {
        self.kit(harness_toolkit::ConnectorsKit::new(service))
    }

    /// What reads pictures: `image_read` is offered over the files kit's
    /// folders. Without it the tool is left out.
    pub fn images(mut self, reader: Arc<dyn harness_toolkit::media::ImageReader>) -> Self {
        self.device.images = Some(reader);
        self
    }

    /// What converts documents: `doc_convert` converts over the files
    /// kit's folders. Without it the tool answers that there is none.
    pub fn documents(
        mut self,
        converter: Arc<dyn harness_toolkit::documents::DocumentConverter>,
    ) -> Self {
        self.device.documents = Some(converter);
        self
    }

    /// What says text aloud: `speak` is offered by the speech kit over the
    /// files kit's folders, and replies can be read aloud.
    pub fn speaker(mut self, speaker: Arc<dyn harness_senses::speech::Speaker>) -> Self {
        self.device.speaker = Some(speaker);
        self
    }

    /// The screen the host glances at and watches (`Deps::desktop`).
    pub fn desktop(mut self, desktop: Arc<dyn harness_senses::screen::Desktop>) -> Self {
        self.desktop = Some(desktop);
        self
    }

    /// What shows notifications: `notify` is registered, for presets that
    /// allow it, and the host posts its own notices.
    pub fn notifier(mut self, notifier: Arc<dyn harness_toolkit::notify::Notifier>) -> Self {
        self.notifier = Some(notifier);
        self
    }

    /// Where a session's artifacts are kept: `artifact_write` is offered.
    /// Without it the tool is left out.
    pub fn artifacts(mut self, store: Arc<dyn harness_toolkit::services::ArtifactStore>) -> Self {
        self.device.artifacts = Some(store);
        self
    }

    /// Where cut results are kept; a new `MemoryResults` unless set.
    pub fn results(mut self, results: Arc<dyn ResultStore>) -> Self {
        self.results = Some(results);
        self
    }

    /// The shell kit over `backend`, with the host's grants and the store
    /// of cut results (made now when none was set). A backend on Windows
    /// is left out: commands there cannot be read for danger yet.
    pub fn exec(mut self, backend: Arc<dyn ExecBackend>) -> Self {
        if backend.platform() == "Windows" {
            return self;
        }
        let results = self
            .results
            .get_or_insert_with(|| Arc::new(harness_tools::MemoryResults::new()))
            .clone();
        let kit = ShellKit::builder(backend, self.grants()).results(results);
        self.kit(kit.build())
    }

    /// Engine tools of the configuration, after the ones it has.
    pub fn tools(mut self, tools: Vec<Arc<dyn harness_tools::Tool>>) -> Self {
        self.cfg.tools.extend(tools);
        self
    }

    /// The model.
    pub fn model(mut self, model: Arc<ScriptedModel>) -> Self {
        self.model = Some(model);
        self
    }

    /// The profile; it replaces the configuration's.
    pub fn profile(mut self, profile: Option<Profile>) -> Self {
        self.profile = Some(profile);
        self
    }

    /// The clock.
    pub fn clock(mut self, clock: Arc<ManualClock>) -> Self {
        self.clock = Some(clock);
        self
    }

    /// The memory store; a new one unless set. The memory kit over it is
    /// registered after every other kit.
    pub fn memory(mut self, store: Arc<FakeMemoryStore>) -> Self {
        self.memory = Some(store);
        self
    }

    /// The session store and the apps' presets; new ones unless set. A
    /// host built over another's, after it, is that host started again.
    pub fn restarted(mut self, store: Arc<MemoryStore>, presets: Arc<MemoryPresets>) -> Self {
        self.store = Some(store);
        self.presets = Some(presets);
        self
    }

    /// The host reads and writes through what `over` makes of its store: a
    /// store that is slow or fails, for a test.
    pub fn store_over(
        mut self,
        over: impl FnOnce(Arc<MemoryStore>) -> Arc<dyn SessionStore> + 'static,
    ) -> Self {
        self.over = Some(Box::new(over));
        self
    }

    /// The grants the host will have: a kit that checks grants (the shell
    /// kit) is given these.
    pub fn grants(&self) -> Arc<MemoryGrants> {
        self.grants.clone()
    }

    /// The host.
    ///
    /// # Panics
    ///
    /// On two kits of one name, as `Host::new` refuses them.
    #[allow(deprecated)]
    pub fn build(self) -> MemoryHost {
        let mut cfg = self.cfg;
        if let Some(p) = self.profile {
            cfg.profile = p;
        }
        let clock = self
            .clock
            .unwrap_or_else(|| Arc::new(ManualClock::new(START_MS)));
        let spawner = Arc::new(MemorySpawner::new(clock.clone()));
        let store = self.store.unwrap_or_else(|| Arc::new(MemoryStore::new()));
        let model = self.model.unwrap_or_default();
        model.use_clock(clock.clone());
        let clients = Arc::new(MemoryClients::default());
        let scopes = Arc::new(MemoryScopes::default());
        scopes.use_clock(clock.clone());
        let blobs = Arc::new(MemoryBlobs::default());
        let presets = self.presets.unwrap_or_default();
        let grants = self.grants;
        let memory = self.memory.unwrap_or_default();
        let mut kits = self.kits;
        let device = self.device.kits(&kits, clock.clone());
        kits.extend(device);
        kits.push(MemoryKit::over(memory.clone()));
        let deps = Deps {
            store: match self.over {
                Some(over) => over(store.clone()),
                None => store.clone(),
            },
            model: model.clone(),
            clients: clients.clone(),
            scopes: scopes.clone(),
            blobs: blobs.clone(),
            spawner: spawner.clone(),
            clock: clock.clone(),
            executor: Arc::new(InProcessExecutor::new(spawner.clone())),
            locale: Arc::new(FixedLocale),
            grants: Some(grants.clone()),
            presets: presets.clone(),
            kits,
            results: self
                .results
                .unwrap_or_else(|| Arc::new(harness_tools::MemoryResults::new())),
            files: None,
            skills: None,
            web: crate::WebDeps {
                deny: self.deny,
                ..Default::default()
            },
            exec: None,
            notifier: self.notifier,
            desktop: self.desktop,
        };
        let host = Host::new(deps, cfg);
        watch_open(&scopes, &host);
        MemoryHost {
            host,
            store,
            model,
            clients,
            scopes,
            blobs,
            presets,
            spawner,
            clock,
            grants,
            memory,
        }
    }
}

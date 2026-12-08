// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where skills come from. The harness never touches a disk: the engine's
//! store finds the skills under its three roots, checks the bundled set
//! against its signed hashes, keeps the review state of personal skills,
//! and hands over only what is switched on. [`MemorySkills`] is the fake;
//! [`contract`] is the suite the fake and the engine's store both run.
//!
//! [`MemorySkills`]: crate::MemorySkills

use harness_core::future::BoxFuture;
use harness_core::{AppId, Millis};

/// Where a skill comes from. When two skills share a name, personal wins
/// over app, and app over bundled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Root {
    /// Shipped with the release, read only, verified by the store.
    Bundled,
    /// A first-party app's own skills.
    App,
    /// Written or imported by the person, and approved by them.
    Personal,
}

impl Root {
    /// The root's name, as presets and results write it.
    pub fn as_str(self) -> &'static str {
        match self {
            Root::Bundled => "bundled",
            Root::App => "app",
            Root::Personal => "personal",
        }
    }

    /// A root by name.
    pub fn parse(name: &str) -> Option<Self> {
        [Root::Bundled, Root::App, Root::Personal]
            .into_iter()
            .find(|r| r.as_str() == name)
    }
}

/// Which skill: its root and its folder's name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SkillAt {
    /// The root.
    pub root: Root,
    /// The skill folder's name.
    pub folder: String,
}

/// One enabled skill as the store hands it over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredSkill {
    /// Which skill.
    pub at: SkillAt,
    /// The text of its `SKILL.md`.
    pub document: String,
    /// The store's hash of the skill's content.
    pub hash: String,
    /// Whether the person pinned it.
    pub pinned: bool,
    /// When it was last loaded, if ever.
    pub last_used: Option<Millis>,
}

/// A refusal the model can read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreError {
    /// A stable code, one of [`crate::errors`].
    pub code: &'static str,
    /// What happened.
    pub message: String,
}

impl StoreError {
    /// An error.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// A store's answer.
pub type StoreResult<T> = Result<T, StoreError>;

/// The folders of a skill whose files `skill_view` shows. Scripts are run
/// with a command, never read here.
pub const FILE_FOLDERS: &[&str] = &["references", "assets"];

/// The longest file name `skill_view` takes, in bytes.
pub const MAX_FILE_BYTES: usize = 256;

/// Whether `file` names a file `skill_view` may show: a relative path under
/// `references/` or `assets/` of at most [`MAX_FILE_BYTES`], with no empty,
/// `.` or `..` part, no backslash and no control character.
pub fn file_ok(file: &str) -> bool {
    let mut parts = file.split('/');
    let first = parts.next().unwrap_or("");
    let rest: Vec<&str> = parts.collect();
    file.len() <= MAX_FILE_BYTES
        && FILE_FOLDERS.contains(&first)
        && !rest.is_empty()
        && rest
            .iter()
            .all(|p| !p.is_empty() && *p != "." && *p != "..")
        && !file.chars().any(|c| c == '\\' || c.is_control())
}

/// The skills an app's sessions may be offered.
///
/// Every method answers for one app: another app's own skills look as if
/// they do not exist. A skill that is switched off, or a personal skill
/// the person has not approved, is not enabled.
pub trait SkillStore: Send + Sync {
    /// Every enabled skill for `app`, ordered by root and folder.
    fn enabled<'a>(&'a self, app: &'a AppId) -> BoxFuture<'a, Vec<StoredSkill>>;

    /// One enabled skill; `None` when it is not there or not enabled.
    fn skill<'a>(&'a self, app: &'a AppId, at: &'a SkillAt) -> BoxFuture<'a, Option<StoredSkill>>;

    /// The files of an enabled skill that [`file_ok`] allows, sorted.
    fn files<'a>(
        &'a self,
        app: &'a AppId,
        at: &'a SkillAt,
    ) -> BoxFuture<'a, StoreResult<Vec<String>>>;

    /// The text of one file of an enabled skill. A name [`file_ok`]
    /// refuses is refused with `skills.file`, whatever is on disk.
    fn read<'a>(
        &'a self,
        app: &'a AppId,
        at: &'a SkillAt,
        file: &'a str,
    ) -> BoxFuture<'a, StoreResult<String>>;

    /// The skill's instructions were loaded at `now`.
    fn used<'a>(&'a self, app: &'a AppId, at: &'a SkillAt, now: Millis) -> BoxFuture<'a, ()>;

    /// Whether any skill is kept in the folder `folder`, whatever its
    /// root, its state (on, off, or proposed and not yet approved) and
    /// the app it belongs to. A personal skill wins over a bundled or an
    /// app skill of its name in every app, so a save of a name any of
    /// them has would replace it once approved, in apps other than the
    /// saving one too. `skill_save` asks before the person is asked, so
    /// that no approval is spent on a name [`propose`](Self::propose)
    /// would refuse. The answer says only that the name is taken, nothing
    /// of the skill or the app it belongs to.
    fn taken<'a>(&'a self, app: &'a AppId, folder: &'a str) -> BoxFuture<'a, bool>;

    /// Keep `document` as a new personal skill in the folder `folder`,
    /// proposed by a session of `app` at `now`. The skill is off and not
    /// approved: it is enabled for no app until the person reads and
    /// approves it in their skills list, which is a separate act from the
    /// approval that let it be saved. Nothing is replaced or shadowed: a
    /// name [`taken`](Self::taken) answers for refuses with
    /// `skills.exists`. A document that breaks the format, or whose name
    /// is not `folder`, refuses with `skills.invalid`. The answer is the
    /// stored content's hash. A bundled or app skill of the name kept
    /// after the proposal would be shadowed by it once approved: the
    /// store refuses to approve a proposal whose name has been taken
    /// since, or keeps the other skill under another name.
    fn propose<'a>(
        &'a self,
        app: &'a AppId,
        folder: &'a str,
        document: &'a str,
        now: Millis,
    ) -> BoxFuture<'a, StoreResult<String>>;
}

pub mod contract;

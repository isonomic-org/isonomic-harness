// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The files kit (`docs/kits-files.md`): the service the eight tools work
//! through, and the logical paths they take. A path is a linked folder's
//! label, then a path inside it, like `Design/notes.md`. The service owns
//! the real locations; the tools never see one.

pub mod attach;
pub mod contract;
pub mod diff;
pub mod docs;
pub mod glob;
pub mod hint;
pub mod ignore;
pub mod indent;
pub mod json_check;
mod kit;
pub mod ladder;
pub mod lines;
mod memory;
pub mod near;
pub mod notebook;
pub mod notes;
mod path;
pub mod pattern;
pub mod placeholder;
pub mod protect;
pub mod secret;
pub mod seen;
mod text;
mod tools;
mod types;

/// What a file name says the file is (shared with the picture tools).
pub mod kinds {
    pub use harness_core::kits::file_kinds::{extension, kind_of, media_type_of, Kind};
}

pub use docs::{DocText, DocumentReader, FakeReader};
pub use kit::FilesKit;
pub use memory::MemoryFs;
pub use path::{resolve, Place};
pub use text::date;
#[allow(deprecated)]
pub use tools::files_kit;
pub use tools::{FilesTool, DEFAULT_CAP, MIN_CAP, READ_MAX, WINDOW_MAX};
pub use types::*;

use harness_core::future::BoxFuture;
use harness_core::kits::files_errors as code;
use harness_core::{AppId, CallId, SessionId};

/// A folder the person linked for an app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Linked {
    /// Stable id, used as the grant scope's id.
    pub id: String,
    /// The name the model and the person see; the first path segment.
    pub label: String,
    /// Linked for reading only.
    pub read_only: bool,
}

/// One entry of a listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its name inside the listed folder.
    pub name: String,
    /// A folder rather than a file.
    pub dir: bool,
    /// Size in bytes; zero for a folder.
    pub size: u64,
    /// Last modified, in milliseconds since the epoch.
    pub modified: i64,
}

/// A service failure, with one of [`harness_core::kits::files_errors`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FsError {
    /// The error code.
    pub code: &'static str,
    /// What the model reads.
    pub message: String,
}

impl FsError {
    /// An error with a code and a message.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// The result of a service call.
pub type FsResult<T> = Result<T, FsError>;

/// Which call a change belongs to. Call ids restart in every session, so
/// a change is named by its session and its call.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ChangeId {
    /// The session.
    pub session: SessionId,
    /// The call in that session.
    pub call: CallId,
}

/// What a change did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    /// Created, replaced, added to or edited a file.
    Write,
    /// Moved or renamed a file or folder: `paths` is from, then to.
    Move,
    /// Moved a file or folder to the Trash.
    Trash,
}

/// Whether a change can be undone now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeState {
    /// [`FileSystem::undo`] would put its places back.
    Undoable,
    /// A later change that is not undone touched this path (inside the
    /// folder): the undo is refused with `files.changed_since`.
    Blocked(String),
    /// It was made with nothing kept: the undo is refused with
    /// `files.not_undoable`.
    NotKept,
    /// This path (inside the folder) no longer holds what the change left:
    /// it was changed outside the engine since, and the undo is refused
    /// with `files.undo_conflict`.
    Conflict(String),
}

/// A change a session made that is not undone, as
/// [`FileSystem::changes`] lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The call that made it.
    pub by: ChangeId,
    /// The linked folder's id.
    pub folder: String,
    /// The paths inside the folder it touched: one, or from and to for a
    /// move.
    pub paths: Vec<String>,
    /// For each of `paths`, whether something was there before the
    /// change: its undo puts that back, or removes what the change made.
    pub existed: Vec<bool>,
    /// What it did.
    pub what: ChangeKind,
    /// Whether it can be undone now.
    pub state: ChangeState,
}

/// One search hit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    /// The path inside the linked folder.
    pub path: String,
    /// Whether it is a folder (name search only).
    pub dir: bool,
    /// For a text hit: the display line (see [`lines`]) that holds the
    /// match, and that display line's text.
    pub line: Option<(usize, String)>,
}

/// Where the files kit reads and writes. The host gives one per engine;
/// [`MemoryFs`] is the fake, and [`contract`] is the suite every
/// implementation passes. Every method takes a resolved [`Place`], and the
/// service checks it again when it acts: the folder is still linked for
/// `place.app`, still writable for a change, and nothing on the way leads
/// out of the folder. Changes are tied to their call so they can be undone.
pub trait FileSystem: Send + Sync {
    /// The folders linked for `app`, in the person's order.
    fn linked(&self, app: &AppId) -> Vec<Linked>;

    /// Whether something is there, and whether it is a folder.
    fn stat<'a>(&'a self, at: &'a Place) -> BoxFuture<'a, FsResult<Option<Entry>>>;

    /// A folder's entries, sorted by name.
    fn list<'a>(&'a self, at: &'a Place) -> BoxFuture<'a, FsResult<Vec<Entry>>>;

    /// A text file's whole content, refused over `max` bytes.
    fn read<'a>(&'a self, at: &'a Place, max: usize) -> BoxFuture<'a, FsResult<String>>;

    /// A text file's whole content and its state, refused over `max`
    /// bytes. Decides text by the rules of the files contract: a sample
    /// of the first 8,192 bytes, a UTF-16 mark, never a device or pipe.
    /// The default is `stat` then `read`, the version from size and date.
    fn open<'a>(&'a self, at: &'a Place, max: usize) -> BoxFuture<'a, FsResult<Opened>> {
        Box::pin(async move {
            let entry = self.stat(at).await?;
            let text = self.read(at, max).await?;
            let version = entry.map_or_else(String::new, |e| format!("{}:{}", e.size, e.modified));
            Ok(Opened {
                text,
                version: Version(version),
                utf16: false,
            })
        })
    }

    /// `max_lines` display lines from display line `first` (from 1), at
    /// most `max_bytes` of them (the first always), and the file's total,
    /// in one pass that holds no more than `max_bytes` plus one 64 KiB
    /// buffer. `first == 0` asks for the last `max_lines` display lines
    /// that fit `max_bytes`. Refused over 64 MiB. The default refuses with
    /// `files.too_large`.
    fn read_window<'a>(
        &'a self,
        at: &'a Place,
        first: usize,
        max_lines: usize,
        max_bytes: usize,
    ) -> BoxFuture<'a, FsResult<Window>> {
        let _ = (first, max_lines, max_bytes);
        let m = format!("{} is too large to read by window here.", at.logical());
        harness_core::future::ready(Err(FsError::new(code::TOO_LARGE, m)))
    }

    /// The file's state, or `None` when nothing is there. The default is
    /// from `stat`, as `"<size>:<modified>"`.
    fn version<'a>(&'a self, at: &'a Place) -> BoxFuture<'a, FsResult<Option<Version>>> {
        Box::pin(async move {
            let entry = self.stat(at).await?;
            Ok(entry
                .filter(|e| !e.dir)
                .map(|e| Version(format!("{}:{}", e.size, e.modified))))
        })
    }

    /// Search under a folder, or in one file. Skips version-control
    /// metadata, ignored entries and, for content, files that are not
    /// text, too large or secret-like. Stops at 50,000 entries or 10
    /// seconds and says so. Hits are paths inside the linked folder. The
    /// default serves `Mode::Names` and `Mode::Text` through `search`, cut
    /// by `after` and `limit`; the other modes are `files.bad_pattern`.
    fn find<'a>(&'a self, at: &'a Place, q: &'a Query<'a>) -> BoxFuture<'a, FsResult<Findings>> {
        Box::pin(async move {
            if !matches!(q.mode, Mode::Names | Mode::Text) {
                let m = "The pattern does not compile: not supported at character 1.";
                return Err(FsError::new(code::BAD_PATTERN, m));
            }
            #[allow(deprecated)]
            let mut hits = self.search(at, q.query, q.mode == Mode::Text).await?;
            match &q.after {
                Some(After::Count(n)) => drop(hits.drain(..(*n).min(hits.len()))),
                Some(After::Hit { path, line }) => hits.retain(|h| {
                    let l = h.line.as_ref().map_or(0, |l| l.0);
                    (h.path.as_str(), l) > (path.as_str(), *line)
                }),
                None => {}
            }
            let more = hits.len() > q.limit;
            hits.truncate(q.limit);
            Ok(Findings {
                hits,
                more,
                ..Findings::default()
            })
        })
    }

    /// [`write_with`](Self::write_with), with a state check, and the state
    /// it left. With `expected` set and another state there, or with
    /// `create` set and something there, nothing is written:
    /// `files.stale`; with `expect` set and other text there,
    /// `files.changed`. The default is `write_with` (with `expect`), then
    /// `version`; no other check.
    fn write_if<'a>(
        &'a self,
        at: &'a Place,
        text: &'a str,
        opts: &'a WriteOpts,
        by: &'a ChangeId,
    ) -> BoxFuture<'a, FsResult<Version>> {
        Box::pin(async move {
            let expect = opts.expect.as_deref();
            self.write_with(at, text, opts.append, expect, by, opts.keep)
                .await?;
            Ok(self.version(at).await?.unwrap_or(Version(String::new())))
        })
    }

    /// The refusals [`undo`](Self::undo) would give now, changing
    /// nothing. The default answers `Ok(())`.
    fn undo_check<'a>(&'a self, app: &'a AppId, by: &'a ChangeId) -> BoxFuture<'a, FsResult<()>> {
        let _ = (app, by);
        harness_core::future::ready(Ok(()))
    }

    /// [`undo_with`](Self::undo_with), keeping what the undo replaces
    /// under the change `under`, so the undo can itself be undone. A kept
    /// undo is not a later change: it holds back neither the undo of an
    /// earlier change nor another kept undo, and it is not listed among
    /// the session's changes. The default is `undo_with`, keeping nothing.
    fn undo_keep<'a>(
        &'a self,
        app: &'a AppId,
        by: &'a ChangeId,
        under: &'a ChangeId,
        overwrite: bool,
    ) -> BoxFuture<'a, FsResult<()>> {
        let _ = under;
        self.undo_with(app, by, overwrite)
    }

    /// Find under a folder, skipping version-control metadata: names by a
    /// forgiving match, best first then by path; or lines holding `query`
    /// as plain text, without case, in path then line order. Files that are
    /// not text are skipped. Kept for one release: use [`find`](Self::find).
    #[deprecated(note = "use FileSystem::find")]
    fn search<'a>(
        &'a self,
        at: &'a Place,
        query: &'a str,
        text: bool,
    ) -> BoxFuture<'a, FsResult<Vec<Hit>>>;

    /// Create or replace a text file, or add to its end, all or nothing.
    /// Keeps what was there, for the undo of `by`. With `expect`, the text
    /// the caller read, the write happens only if [`read`](Self::read)
    /// would return exactly that text for the file now (line endings and a
    /// byte order mark included), checked and written as one step; an
    /// append then adds to that text. Otherwise nothing changes, nothing
    /// is kept for undo, and the error is `files.changed`. One step
    /// against every change made through the service; against a change
    /// made to the folder some other way, as close to one as the place
    /// the files are kept allows.
    fn write<'a>(
        &'a self,
        at: &'a Place,
        text: &'a str,
        append: bool,
        expect: Option<&'a str>,
        by: &'a ChangeId,
    ) -> BoxFuture<'a, FsResult<()>>;

    /// Move inside one folder. Never replaces what is at `to`.
    fn rename<'a>(
        &'a self,
        from: &'a Place,
        to: &'a Place,
        by: &'a ChangeId,
    ) -> BoxFuture<'a, FsResult<()>>;

    /// Move to the Trash.
    fn trash<'a>(&'a self, at: &'a Place, by: &'a ChangeId) -> BoxFuture<'a, FsResult<()>>;

    /// Undo what `by` changed, if it changed anything. Refused with
    /// `files.changed_since`, changing nothing, while a later change that
    /// is not undone (a purged session's included) touched any of the
    /// same places, whichever app made it; a folder `by` made goes once
    /// nothing is left in it. A change made with nothing kept (`keep`
    /// false) is refused with `files.not_undoable`. Refused with
    /// `files.undo_conflict`, changing nothing, while a place `by` touched
    /// holds anything but what `by` left there (changed outside the engine
    /// since; edited back, it undoes again, so the content counts, not its
    /// time), or a folder above one is no longer a folder.
    fn undo<'a>(&'a self, app: &'a AppId, by: &'a ChangeId) -> BoxFuture<'a, FsResult<()>>;

    /// [`undo`](Self::undo), told whether the person confirmed that it
    /// may overwrite what was changed outside the engine since. With
    /// `overwrite`, a place holding something other than what `by` left is
    /// put back all the same: what is there now (an edited file, a file or
    /// folder added since) goes to the Trash, never away; a folder above
    /// what comes back that was removed is made again; and the service
    /// notes that this undo overwrote, with what it moved to the Trash.
    /// Every other refusal stays, `files.changed_since` and every
    /// permission check included, and so does `files.undo_conflict` for a
    /// folder above a place that is now a file. All or nothing: every
    /// place it touches, both ends of a move, and every folder above them
    /// is checked before anything is written or moved; if one fails it is
    /// refused and nothing changes. Without `overwrite` it is `undo`. The
    /// default is `undo` either way, which does not pass `files::contract`
    /// for a service that refuses with `files.undo_conflict`; a service
    /// that wraps another passes this on, or the overwrite is lost.
    fn undo_with<'a>(
        &'a self,
        app: &'a AppId,
        by: &'a ChangeId,
        overwrite: bool,
    ) -> BoxFuture<'a, FsResult<()>> {
        let _ = overwrite;
        self.undo(app, by)
    }

    /// [`write`](Self::write), told what this call's approval said:
    /// `keep` is the call's own answer from
    /// [`reversible_at`](Self::reversible_at), asked once at access. With
    /// `keep` false the person was told the change cannot be undone, and
    /// nothing need be kept. With `keep` true they were told it can: keep
    /// what it replaces, or refuse it (the place may have changed since the
    /// answer). `expect` is as in `write`. The default writes as `write`
    /// does.
    fn write_with<'a>(
        &'a self,
        at: &'a Place,
        text: &'a str,
        append: bool,
        expect: Option<&'a str>,
        by: &'a ChangeId,
        keep: bool,
    ) -> BoxFuture<'a, FsResult<()>> {
        let _ = keep;
        self.write(at, text, append, expect, by)
    }

    /// [`rename`](Self::rename), told this call's answer, as
    /// [`write_with`](Self::write_with).
    fn rename_with<'a>(
        &'a self,
        from: &'a Place,
        to: &'a Place,
        by: &'a ChangeId,
        keep: bool,
    ) -> BoxFuture<'a, FsResult<()>> {
        let _ = keep;
        self.rename(from, to, by)
    }

    /// [`trash`](Self::trash), told this call's answer, as
    /// [`write_with`](Self::write_with).
    fn trash_with<'a>(
        &'a self,
        at: &'a Place,
        by: &'a ChangeId,
        keep: bool,
    ) -> BoxFuture<'a, FsResult<()>> {
        let _ = keep;
        self.trash(at, by)
    }

    /// Whether changes in `folder` can be undone by the engine.
    fn reversible(&self, folder: &str) -> bool;

    /// Whether a change at `at` can be undone: a service that keeps what
    /// a change replaced only up to a size, say, answers `false` for a
    /// file over it, and the change asks as one that cannot be undone
    /// instead of being refused. Asked once per call, before the change,
    /// about the place as it is then (`at.path` is the path inside the
    /// linked folder); the result says the same, and the change itself is
    /// told the answer (`write_with`, `rename_with`, `trash_with`). The
    /// default answers for the folder.
    fn reversible_at(&self, at: &Place) -> bool {
        self.reversible(&at.folder)
    }

    /// The changes `session` of `app` made that are not undone, newest
    /// first, at most `max`, each with the state [`undo`](Self::undo)
    /// would act on now. Never another session's or another app's. A
    /// change whose session was forgotten is not listed. The default lists
    /// none, so nothing can be undone from the chat.
    fn changes<'a>(
        &'a self,
        app: &'a AppId,
        session: &'a SessionId,
        max: usize,
    ) -> BoxFuture<'a, Vec<Change>> {
        let _ = (app, session, max);
        harness_core::future::ready(Vec::new())
    }

    /// Drop what was kept for the undo of every change `sessions` made:
    /// those sessions were purged, and a kept file's content is the
    /// person's data. The files stay as they are now; an undo of such a
    /// change afterwards changes nothing, and the places it touched stay
    /// held against an earlier change's undo.
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, FsResult<()>>;
}

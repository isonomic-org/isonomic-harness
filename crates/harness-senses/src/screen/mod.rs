// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The person's screen (`docs/kits-computer.md`): windows read as lines
//! with refs, still pictures, and input sent to other apps, through the
//! [`Desktop`] an engine implements over its helper. The `computer` kit's
//! tools ([`ComputerKit`]) are the only way a model reaches it; every
//! action is resolved by the backend before the person is asked, and what
//! runs is what the card showed.
//!
//! [`fake::ScriptedDesktop`] is the in-memory backend, and [`contract`]
//! the suite every backend passes.

// The helpers the kit's tools share are used once the tools land.
#![allow(dead_code)]

pub mod contract;
pub mod diff;
pub mod fake;
pub mod geometry;
pub mod keys;
// mod kit;
pub mod lines;
pub mod lists;
// mod state;
pub mod steps;
// pub mod tools;

// pub use kit::{ComputerKit, ComputerSettings};

use crate::SenseResult;
pub use harness_core::capture::AppRef;
use harness_core::future::BoxFuture;
use harness_core::{BlobId, CallId, CaptureId, Millis, SessionId};

/// Where a view's lines came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewSource {
    /// The accessibility tree.
    Tree,
    /// Text recognition.
    Recognised,
}

/// A window as text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenView {
    /// Which state of the screen the refs belong to. Unique in a session:
    /// it names the app and the window too. Opaque to the model.
    pub state: u64,
    /// The app.
    pub app: AppRef,
    /// The window's title.
    pub window: String,
    /// Where the lines came from.
    pub source: ViewSource,
    /// The element lines ([`lines`]), without a header.
    pub text: String,
    /// Other apps with a window on screen, not excluded, frontmost first.
    pub others: Vec<AppRef>,
    /// The walk hit a limit (elements, depth or time).
    pub partial: bool,
    /// What was passed over when no app was named: "Keys (excluded)" or
    /// "a private window".
    pub skipped: Vec<String>,
    /// The window's size in points.
    pub size: (u32, u32),
}

/// What `screen_act` can do.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScreenAction {
    /// Press.
    Click,
    /// Open.
    DoubleClick,
    /// Show its menu.
    RightClick,
    /// The middle button.
    MiddleClick,
    /// Type text.
    Type,
    /// Write a value.
    Set,
    /// Press a chord.
    Key,
    /// Pick an option.
    Select,
    /// Scroll, or scroll into view.
    Scroll,
    /// Drag from one spot to another.
    Drag,
    /// Choose a menu item by its path.
    Menu,
    /// Start an app in the background.
    Open,
    /// Bring an app or one of its windows to the front.
    Focus,
    /// Ask an app to quit.
    Quit,
    /// Size the front window.
    Resize,
}

/// Where an action lands.
#[derive(Clone, Debug, PartialEq)]
pub enum Spot {
    /// An element of the state, by ref (`e7`, or `o4` for recognised text).
    Element(String),
    /// A point in the window, in points from its top-left corner.
    Point {
        /// Across.
        x: f64,
        /// Down.
        y: f64,
    },
}

/// Whether an action may bring the app to the front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Front {
    /// After the quiet-input gate.
    Ask,
    /// Never.
    Never,
}

/// How an action reached the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The element's own action.
    Element,
    /// Events posted to the app, which stays behind.
    Background,
    /// Real events, with the app brought to the front.
    Front,
    /// The clipboard and the paste command.
    Paste,
    /// Key events.
    Keys,
}

impl Route {
    /// The words the result shows in brackets.
    pub fn words(self) -> &'static str {
        match self {
            Route::Element => "by element",
            Route::Background => "by events, in the background",
            Route::Front => "in front",
            Route::Paste => "by paste",
            Route::Keys => "by keys",
        }
    }
}

/// One action to resolve.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenAsk {
    /// The session.
    pub session: SessionId,
    /// The call.
    pub call: CallId,
    /// The state the spot belongs to; 0 for an action on an app by name.
    pub state: u64,
    /// The app, for `Open`, `Focus`, `Quit`; else `None` (the state names it).
    pub app: Option<AppRef>,
    /// What to do.
    pub action: ScreenAction,
    /// Where.
    pub spot: Option<Spot>,
    /// Text, chord, option, direction, menu path or size, already parsed
    /// and written in its canonical form.
    pub text: String,
    /// The end of a drag.
    pub to: Option<Spot>,
    /// Whether it may bring the app to the front.
    pub front: Front,
    /// Step and count when the call is one step of a batch (from 1).
    pub batch: Option<(u8, u8)>,
}

/// An action resolved before the person is asked. Holds everything `act`
/// needs, so what runs is what was shown.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenTarget {
    /// What was asked.
    pub ask: ScreenAsk,
    /// The app it lands in.
    pub app: AppRef,
    /// The window's title.
    pub window: String,
    /// The element as the view showed it: role and name, `button "Buy"`.
    /// Empty for a point.
    pub label: String,
    /// The helper's judgement that this submits or sends (a default button).
    pub sends: bool,
    /// The app is a terminal, an editor or a script runner.
    pub code_app: bool,
    /// The person used this window since `ask.state` was read.
    pub person_used: bool,
    /// The route the helper will try first.
    pub route: Route,
}

/// Something the helper has to say about an action that ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    /// Line breaks were replaced by spaces.
    LineBreaksLeftOut,
    /// The paste command was sent and the app did not take the data.
    PasteNotTaken,
    /// Another program wrote the clipboard during a paste; it was left.
    ClipboardLeft,
    /// The field does not hold the typed text; this is what it holds
    /// (at most 200 characters).
    FieldShows(String),
    /// The element was found again by identity after the window changed.
    Refound,
    /// The app shows a save dialog.
    SaveDialog,
    /// How far the content scrolled, as the app reports it.
    Scrolled(String),
}

/// An action that ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenActed {
    /// How it reached the app.
    pub route: Route,
    /// The window after it settled; `None` after `Quit` when the app is gone.
    pub view: Option<ScreenView>,
    /// What the helper has to say, in order.
    pub notes: Vec<Note>,
}

/// The state of one operating-system permission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permit {
    /// Given.
    Granted,
    /// Refused.
    Denied,
    /// Not known: the helper is absent.
    Unknown,
}

/// The permissions the screen needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeskStatus {
    /// Reading windows and acting on elements.
    pub accessibility: Permit,
    /// Pictures and text recognition.
    pub screen_recording: Permit,
    /// Input events.
    pub post_events: Permit,
}

/// Where a window is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowPlace {
    /// Plainly on screen.
    OnScreen,
    /// In the dock.
    Minimized,
    /// Its app is hidden.
    Hidden,
    /// On another desktop space.
    OtherSpace,
    /// In full screen.
    FullScreen,
}

/// One window in a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowInfo {
    /// Its title.
    pub title: String,
    /// Its size in points.
    pub size: (u32, u32),
    /// Where it is.
    pub place: WindowPlace,
}

/// One app in a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppWindows {
    /// The app.
    pub app: AppRef,
    /// It is the frontmost app.
    pub front: bool,
    /// It runs (an app asked for by name may be installed only).
    pub running: bool,
    /// Never read; `windows` is empty.
    pub excluded: bool,
    /// At most 30, frontmost first.
    pub windows: Vec<WindowInfo>,
}

/// A region of a picture, in that picture's pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width.
    pub w: u32,
    /// Height.
    pub h: u32,
}

/// What to take a picture of.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PictureAsk {
    /// The app's identifier; `None` for the app in use; `"screen"` for
    /// the main display.
    pub app: Option<String>,
    /// A region of the window: the region and the size of the full
    /// picture it was given in.
    pub region: Option<(Region, (u32, u32))>,
    /// The longest edge of the stored picture, in pixels.
    pub long_edge: u32,
}

impl PictureAsk {
    /// A picture of a whole window.
    pub fn window(app: Option<String>, long_edge: u32) -> Self {
        Self {
            app,
            region: None,
            long_edge,
        }
    }

    /// A picture of `region` of a window whose full picture is `of`.
    pub fn region(app: String, region: Region, of: (u32, u32), long_edge: u32) -> Self {
        Self {
            app: Some(app),
            region: Some((region, of)),
            long_edge,
        }
    }
}

/// One recognised text box, in the stored picture's pixels (its centre).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recognised {
    /// What was read.
    pub text: String,
    /// Across.
    pub x: u32,
    /// Down.
    pub y: u32,
}

/// A stored picture. The harness never holds its bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    /// The stored JPEG.
    pub blob: BlobId,
    /// Its size in bytes.
    pub bytes: u64,
    /// A hash of the stored bytes, for "same as before".
    pub hash: u64,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Stored pixels per native pixel, at most 1 for a whole window.
    pub scale: f64,
    /// The app.
    pub app: AppRef,
    /// The window's title.
    pub window: String,
    /// The window's size in points when the picture was taken.
    pub window_size: (u32, u32),
    /// Recognised text in reading order; `None` when recognition failed.
    pub lines: Option<Vec<Recognised>>,
    /// Windows left out of a display picture: "Keys (excluded)".
    pub left_out: Vec<String>,
}

/// What to wait for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitAsk {
    /// The app's identifier.
    pub app: String,
    /// Empty: only wait.
    pub text: String,
    /// Wait until the text is gone.
    pub gone: bool,
    /// The longest wait.
    pub ms: u64,
}

/// How a wait ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waited {
    /// The text was found (or, with `gone`, is gone). Always false with no text.
    pub met: bool,
    /// When it ended, from its start.
    pub after_ms: u64,
    /// The window as it is now, when `met` and text was given without `gone`.
    pub view: Option<ScreenView>,
}

/// What the clipboard holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Clip {
    /// Plain text.
    Text(String),
    /// No text; the kinds present in words: "a picture", "files".
    Other(Vec<String>),
}

/// The result of pointing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pointed {
    /// Role and name.
    pub label: String,
    /// False: off screen or covered.
    pub shown: bool,
}

/// The window in use, in brief, for the context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Glance {
    /// The app.
    pub app: AppRef,
    /// The window's title.
    pub window: String,
    /// The selected text, if any.
    pub selection: Option<String>,
    /// Where the lines came from.
    pub source: ViewSource,
    /// The lines.
    pub text: String,
    /// When it was taken.
    pub at: Millis,
}

/// A screen the harness can read and act on: the person's desktop through
/// the helper, or a display inside a contained environment. The only way
/// the harness reaches a screen. Carries no policy: the verdict is decided
/// from the resolved target before `act` is called.
pub trait Desktop: Send + Sync {
    /// The permission states. Never opens a system dialog.
    fn status(&self) -> DeskStatus;
    /// Running apps that have a window, frontmost first then by last use,
    /// at most 20; excluded apps by name only; never this product's own.
    /// With `app`, that app alone (running or installed), by identifier
    /// or exact name.
    fn apps<'a>(
        &'a self,
        s: &'a SessionId,
        app: Option<&'a str>,
    ) -> BoxFuture<'a, SenseResult<Vec<AppWindows>>>;
    /// The frontmost window of `app` (an identifier; `None`: the app the
    /// person was last using that is not this product), as text with refs.
    fn read<'a>(
        &'a self,
        s: &'a SessionId,
        app: Option<&'a str>,
    ) -> BoxFuture<'a, SenseResult<ScreenView>>;
    /// Take a still picture, scale it, store it as a JPEG blob for `s`.
    fn picture<'a>(
        &'a self,
        s: &'a SessionId,
        ask: &'a PictureAsk,
    ) -> BoxFuture<'a, SenseResult<Picture>>;
    /// Delete stored pictures.
    fn discard<'a>(&'a self, s: &'a SessionId, blobs: &'a [BlobId]) -> BoxFuture<'a, ()>;
    /// What the action would touch. Changes nothing. Refuses a stale state,
    /// an element that cannot take the action, a secure field, a protected
    /// or excluded app, a blocked key, a point outside the window.
    fn target<'a>(&'a self, ask: &'a ScreenAsk) -> BoxFuture<'a, SenseResult<ScreenTarget>>;
    /// Do it. Refused as stale when the window changed since `target` and
    /// the element cannot be found again by identity.
    fn act<'a>(&'a self, at: &'a ScreenTarget) -> BoxFuture<'a, SenseResult<ScreenActed>>;
    /// Show a mark on an element for a few seconds. Sends no input.
    fn point<'a>(
        &'a self,
        s: &'a SessionId,
        state: u64,
        element: &'a str,
        label: &'a str,
    ) -> BoxFuture<'a, SenseResult<Pointed>>;
    /// Wait for text in the app's frontmost window, or for it to be gone,
    /// or for the time. Ends at once on `cancel`.
    fn wait<'a>(
        &'a self,
        s: &'a SessionId,
        call: &'a CallId,
        ask: &'a WaitAsk,
    ) -> BoxFuture<'a, SenseResult<Waited>>;
    /// Stop the work of one call: a wait ends, an action stops before its
    /// next event and releases what it holds.
    fn cancel(&self, s: &SessionId, call: &CallId);
    /// The clipboard's plain text. A concealed entry is `computer.secret_clip`.
    fn clip_read<'a>(&'a self, s: &'a SessionId) -> BoxFuture<'a, SenseResult<Clip>>;
    /// Replace the clipboard with plain text. Keeps the entry from before
    /// the session's first write.
    fn clip_write<'a>(&'a self, s: &'a SessionId, text: &'a str) -> BoxFuture<'a, SenseResult<()>>;
    /// Put back the entry kept by `clip_write`. False when none is kept.
    fn clip_restore<'a>(&'a self, s: &'a SessionId) -> BoxFuture<'a, SenseResult<bool>>;
    /// The window the person was last using, in brief, for the context.
    fn glance<'a>(&'a self, s: &'a SessionId, cap: usize) -> BoxFuture<'a, SenseResult<Glance>>;
    /// Keep a short buffer of glances for `s` until `unwatch`.
    fn watch<'a>(&'a self, s: &'a SessionId, c: &'a CaptureId) -> BoxFuture<'a, SenseResult<()>>;
    /// Stop keeping glances for `s`.
    fn unwatch<'a>(&'a self, s: &'a SessionId, c: &'a CaptureId) -> BoxFuture<'a, ()>;
    /// The glance nearest to `minutes` ago, if a watch holds one.
    fn recall<'a>(&'a self, s: &'a SessionId, minutes: u32) -> BoxFuture<'a, SenseResult<Glance>>;
    /// Drop everything kept for these sessions: states, targets, pictures'
    /// coordinate spaces, the kept clipboard entry.
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()>;
    /// "host" or "cell", for the result's meta.
    fn backend(&self) -> &'static str {
        "host"
    }
}

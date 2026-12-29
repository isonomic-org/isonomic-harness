// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The browser kit's limits and the values a [`Surface`](super::Surface)
//! hands over: pages, targets, what an action did, dialogs, events, the
//! console and how a takeover ended.

use harness_core::SessionId;

/// The most pages a session has open.
pub const MAX_PAGES: usize = 3;
/// A page with no call for this long is closed, in milliseconds.
pub const IDLE_MS: u64 = 30 * 60 * 1000;
/// The most lines of page text.
pub const MAX_LINES: usize = 800;
/// The longest name on a line, in bytes.
pub const MAX_NAME: usize = 120;
/// The longest value on a line, in bytes.
pub const MAX_VALUE: usize = 100;
/// The most options a list shows.
pub const MAX_OPTIONS: usize = 5;
/// The most frames a page shows.
pub const MAX_FRAMES: usize = 8;
/// The most lines a frame shows.
pub const MAX_FRAME_LINES: usize = 200;
/// The deepest frame read.
pub const MAX_FRAME_DEPTH: usize = 8;
/// The longest text `type` takes, in bytes.
pub const MAX_TYPED: usize = 10_000;
/// The element list must rest this long to be settled, in milliseconds.
pub const QUIET_MS: u64 = 80;
/// The most an action waits for the page to settle.
pub const SETTLE_MS: u64 = 800;
/// The most a load waits past its load event to settle.
pub const LOAD_SETTLE_MS: u64 = 3_000;
/// A request running longer than this does not hold settling up.
pub const STALE_REQUEST_MS: u64 = 1_500;
/// The most a navigation takes.
pub const NAVIGATE_MS: u64 = 30_000;
/// The most an element takes to be ready for an action.
pub const ELEMENT_MS: u64 = 5_000;
/// The most a wait for words takes.
pub const WAIT_MS: u64 = 30_000;
/// The most a wait for the page to settle takes.
pub const WAIT_SETTLE_MS: u64 = 10_000;
/// The longest dialog text, in bytes.
pub const MAX_DIALOG: usize = 300;
/// The most dialogs held on a page.
pub const MAX_DIALOGS: usize = 8;
/// A dialog held this long is dismissed, in milliseconds.
pub const DIALOG_MS: u64 = 5 * 60 * 1000;
/// The console messages kept per page.
pub const MAX_CONSOLE: usize = 50;
/// The longest console message, in bytes.
pub const MAX_MESSAGE: usize = 300;
/// A takeover with no input from the person ends after this.
pub const CONTROL_IDLE_MS: u64 = 5 * 60 * 1000;
/// The most bytes of a change report.
pub const REPORT_BYTES: usize = 2048;
/// The most lines of a change report.
pub const REPORT_LINES: usize = 40;

/// What kind of dialog a page holds open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    /// Yes or no.
    Confirm,
    /// A question with a typed answer.
    Prompt,
    /// Whether to leave the page.
    Leave,
}

impl DialogKind {
    /// `confirm`, `prompt` or `leave`.
    pub fn name(self) -> &'static str {
        match self {
            DialogKind::Confirm => "confirm",
            DialogKind::Prompt => "prompt",
            DialogKind::Leave => "leave",
        }
    }
}

/// A dialog a page opened and the browser holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dialog {
    /// Its kind.
    pub kind: DialogKind,
    /// Its text, at most [`MAX_DIALOG`] bytes, clipped with an ellipsis.
    pub text: String,
    /// A prompt's default answer.
    pub default: Option<String>,
}

/// A page as it is now. Build with `View { .., ..Default::default() }`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct View {
    /// The page's id in its session, like `p1`. Never reused.
    pub page: String,
    /// Its title.
    pub title: String,
    /// The address it is on, after redirects.
    pub address: String,
    /// The registered name of the site it is on: the scope of an action.
    pub site: String,
    /// The page text (written by [`render`](super::text::render)), or its
    /// readable text for [`Surface::text`](super::Surface::text).
    pub text: String,
    /// The oldest dialog waiting on the page.
    pub dialog: Option<Dialog>,
    /// The page had not settled when the bound was reached.
    pub loading: bool,
    /// Requests to refused addresses or sites since the last navigation.
    pub blocked: u32,
    /// Console errors that arrived since the last view of this page.
    pub new_errors: u32,
    /// Other sites whose frames the text holds, in page order.
    pub frame_sites: Vec<String>,
}

/// One open page, as a result lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenPage {
    /// Its id.
    pub page: String,
    /// Its title.
    pub title: String,
    /// The site it is on.
    pub site: String,
}

/// What `page_act` can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Click an element.
    Click,
    /// Replace a field's content.
    Type,
    /// Pick an option of a list.
    Select,
    /// Submit the form an element belongs to.
    Submit,
    /// Press one key.
    Press,
    /// Point at an element.
    Hover,
    /// Scroll the page up or down one screen.
    Scroll,
    /// Go back one page.
    Back,
    /// Wait for words to appear or go, or for the page to settle.
    Wait,
    /// Answer the waiting dialog yes.
    Accept,
    /// Answer the waiting dialog no.
    Dismiss,
}

impl Action {
    /// Every action, in the order the spec names them.
    pub const ALL: [Action; 11] = [
        Action::Click,
        Action::Type,
        Action::Select,
        Action::Submit,
        Action::Press,
        Action::Hover,
        Action::Scroll,
        Action::Back,
        Action::Wait,
        Action::Accept,
        Action::Dismiss,
    ];

    /// The name the model gives.
    pub fn name(self) -> &'static str {
        match self {
            Action::Click => "click",
            Action::Type => "type",
            Action::Select => "select",
            Action::Submit => "submit",
            Action::Press => "press",
            Action::Hover => "hover",
            Action::Scroll => "scroll",
            Action::Back => "back",
            Action::Wait => "wait",
            Action::Accept => "accept",
            Action::Dismiss => "dismiss",
        }
    }

    /// An action by name.
    pub fn named(name: &str) -> Option<Action> {
        Action::ALL.into_iter().find(|a| a.name() == name)
    }

    /// Whether it can act on one element: click, type, select, submit,
    /// hover and press.
    pub fn on_element(self) -> bool {
        matches!(
            self,
            Action::Click
                | Action::Type
                | Action::Select
                | Action::Submit
                | Action::Hover
                | Action::Press
        )
    }

    /// Whether it must name an element: all of the above but press.
    pub fn needs_ref(self) -> bool {
        self.on_element() && self != Action::Press
    }

    /// Whether it takes text: type (which may be empty), select, press.
    pub fn takes_text(self) -> bool {
        matches!(self, Action::Type | Action::Select | Action::Press)
    }

    /// Whether it answers a dialog: accept and dismiss.
    pub fn answers(self) -> bool {
        matches!(self, Action::Accept | Action::Dismiss)
    }
}

/// The keys `press` takes, in the order the error text lists them.
pub const KEYS: [&str; 14] = [
    "Enter",
    "Escape",
    "Tab",
    "Backspace",
    "Delete",
    "Space",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Home",
    "End",
    "PageUp",
    "PageDown",
];

/// What an action will touch, resolved before the person is asked: the
/// page as it was then, the site that receives the input and the
/// element's label. The action runs on this and is refused when the page
/// has changed since.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// The session whose page it is.
    pub session: SessionId,
    /// The page.
    pub page: String,
    /// The site that receives the input: the site of the frame that holds
    /// the element, or the page's site. The scope of the action.
    pub site: String,
    /// The page's own site when `site` is a frame's and differs.
    pub within: Option<String>,
    /// `role "name"`; for page actions `the page`; for a dialog answer
    /// `dialog`.
    pub label: String,
    /// The element's ref; none for actions on the page.
    pub element: Option<String>,
    /// Which state of the page the ref belongs to, as the service counts
    /// it. Opaque to the tools.
    pub state: u64,
    /// The dialog an accept or dismiss would answer.
    pub dialog: Option<Dialog>,
}

/// Something a page did that the browser refused or closed by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageEvent {
    /// An alert was shown and closed.
    Message {
        /// Its text, clipped to [`MAX_DIALOG`] bytes.
        text: String,
    },
    /// A download was started and cancelled.
    Download {
        /// The file's name, clipped to 120 bytes.
        name: String,
        /// Its type.
        kind: String,
        /// Where it came from.
        address: String,
    },
    /// A hand-off to another application was refused.
    HandOff {
        /// The address's scheme, without `:`.
        scheme: String,
    },
    /// The page opened another page, which took a slot.
    Opened {
        /// The new page's id.
        page: String,
    },
    /// The page tried to open another page and none was free.
    OpenRefused,
    /// A permission prompt was refused.
    Permission {
        /// `your location`, `the camera`, `the microphone`,
        /// `notifications` or `the clipboard`.
        what: String,
    },
    /// A file chooser opened and was closed.
    Chooser,
    /// Held dialogs were dismissed: over [`MAX_DIALOGS`], or after
    /// [`DIALOG_MS`].
    Dismissed {
        /// How many.
        count: u32,
    },
}

/// What an action did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Acted {
    /// What changed, as [`report::changed`](super::report::changed)
    /// wrote it: one or more sentences.
    pub changed: String,
    /// Whether the action led to another address.
    pub navigated: bool,
    /// The page after it, with fresh refs.
    pub view: View,
}

/// One console message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsoleLine {
    /// `error`, `warning`, `info` or `log`.
    pub level: &'static str,
    /// At most [`MAX_MESSAGE`] bytes.
    pub text: String,
    /// Where it came from, as `script.js:12`; may be empty.
    pub at: String,
}

/// A page's console since its last navigation.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Console {
    /// The kept messages, oldest first.
    pub lines: Vec<ConsoleLine>,
    /// Older messages were dropped.
    pub dropped: bool,
}

/// How a takeover ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Released {
    /// The page the person took over.
    pub page: String,
    /// The site it was on at release.
    pub site: String,
    /// Whether the person typed into a secret field while in control.
    pub filled_secret: bool,
}

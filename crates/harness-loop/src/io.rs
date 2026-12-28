// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What goes into the loop and what comes out of it.

use crate::Placed;
use harness_core::access::{Access, GrantAnswer};
use harness_core::*;
use harness_log::ModelEvent;
use harness_tools::{ToolDone, ToolOutput};

/// One input to the loop.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    /// The person sent input. `context` is what the engine knows (local
    /// date, time zone, language, and a location only when the person opted
    /// in); the context link applies the preset's settings to it.
    User {
        /// The message.
        content: Vec<Block>,
        /// The request context.
        context: Option<RequestContext>,
        /// The memory the host placed for the turn, recorded on its
        /// context record by reference; `None` for a session without
        /// memory.
        memory: Option<Placed>,
    },
    /// The linked folders' instruction files as they are now (top files,
    /// then nested), for the next turn's context record (MEM-24).
    Notes(Vec<harness_core::notes::FolderNotes>),
    /// Continue the sealed partial reply of the last turn.
    Continue,
    /// Stop the current turn.
    Cancel,
    /// A budget kept by the host (per session or per app) ran out.
    BudgetStop(BudgetHit),
    /// The host's watchdog or executor found a fault: seal the turn as
    /// failed, write `session.status(failed)`, take no more input.
    Fail(ErrorInfo),
    /// A streamed event for a step's request. One for a step that is no
    /// longer the running one (a stream that outlived a cancel) is dropped.
    Model {
        /// The step whose request streamed it.
        step: StepId,
        /// The event.
        event: ModelEvent,
    },
    /// A step's request failed. Dropped, as a streamed event is, when the
    /// step is no longer the running one.
    ModelError {
        /// The step whose request failed.
        step: StepId,
        /// The failure.
        error: ErrorInfo,
    },
    /// A tool finished, or asks the person.
    Tool {
        /// The call.
        call: CallId,
        /// Its output.
        output: ToolOutput,
    },
    /// An approval was decided. The host has checked who decided and their
    /// user-action token.
    Decision(ApprovalDecision),
    /// The host resolved a kit call ([`Output::Resolve`]): the access and
    /// the grant check's answer, or the failure that is the call's result.
    Resolved {
        /// The call.
        call: CallId,
        /// What resolving and the grant check said.
        result: Result<(Access, GrantAnswer), ToolDone>,
    },
    /// A question was answered.
    Answer(Answer),
    /// The owner app disconnected.
    ClientGone,
    /// The owner app reconnected.
    ClientBack,
    /// The tool set changed (a client registered tools).
    Tools(Vec<ToolSpec>),
    /// The offer was made again at a turn boundary: the tools offered,
    /// the ones found through `find_tool`, and the line naming them.
    Offer {
        /// The offered tools, as for [`Input::Tools`].
        tools: Vec<ToolSpec>,
        /// The findable tools, in admission order.
        findable: Vec<ToolSpec>,
        /// The line of the system text naming them.
        left_out_line: Option<String>,
    },
    /// The person renamed the session.
    Rename(String),
    /// The person asked for a compaction. Refused in a turn (`Busy`) and
    /// when there is nothing to gain (`NothingToCompact`); otherwise the
    /// next reply step compacts first, and the answer is
    /// [`Report::CompactAccepted`](crate::Report::CompactAccepted).
    Compact,
    /// Check deadlines: approvals and client calls; a retry whose wait
    /// is over sends its request.
    Tick,
    /// Output of a running call so far, for the live channel only
    /// (`tool_output` deltas); refused once the call is not running.
    ToolProgress {
        /// The call.
        call: CallId,
        /// The appended output.
        text: String,
    },
    /// A capture started, heard something, was stopped or was delivered.
    Capture(crate::CaptureInput),
    /// An event the engine itself reports about the session (a process
    /// ended, the person stopped one or typed into one). Written at once
    /// when no step is open; otherwise held and written, in arrival
    /// order, directly before the next `step.start`. Never starts a turn.
    Notice(Event),
    /// A text notice ([`Notice`](crate::notice::Notice)) to place before
    /// the next reply step of an open turn, or of the next turn. Never
    /// starts a turn.
    TextNotice(crate::notice::Notice),
    /// A helper's task: opens a turn with cause `delegate`. Never heard as
    /// the person.
    Delegate {
        /// The task, as the helper's first message.
        task: String,
    },
    /// The person changed the session's mode: written as a
    /// `session.status` with the mode, and told to the model by notice.
    Mode(Mode),
}

/// One output of the loop.
#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    /// Persist, then publish.
    Event(SessionEvent),
    /// Publish on the lossy live channel; never stored.
    Delta(LiveDelta),
    /// Make this request; stream its events back as [`Input::Model`].
    Request {
        /// The step.
        step: StepId,
        /// The request, exactly as replay rebuilds it.
        request: harness_log::ModelRequest,
    },
    /// Abandon the step's request.
    CancelRequest(StepId),
    /// Run this call: an engine tool in the host, a client tool in the app.
    RunTool {
        /// The call as recorded.
        call: ToolCall,
        /// Its tool.
        spec: ToolSpec,
    },
    /// Resolve a kit call (its spec has a scope) before policy judges it:
    /// ask the tool for its access and the grants for the tool's act on
    /// that scope, then answer with [`Input::Resolved`].
    Resolve {
        /// The call as recorded.
        call: ToolCall,
        /// Its tool.
        spec: ToolSpec,
    },
    /// Abandon a running call.
    CancelTool(CallId),
    /// Call `handle` again with any input (a `Tick` will do) at or after
    /// this time: a retry waits for it. At most one wake is outstanding
    /// per session; a later one replaces it. The host turns it into a
    /// timer.
    Wake {
        /// The time to come back.
        at: Millis,
    },
    /// Live news of a capture; never stored.
    Capture(crate::CaptureDelta),
    /// Stop a capture's listener.
    StopListening {
        /// The capture.
        capture: CaptureId,
        /// Drop what is not yet written down; the capture has ended.
        cancel: bool,
        /// Then read where text would go now, for
        /// [`CaptureInput::Target`](crate::CaptureInput::Target).
        focus: bool,
    },
    /// Show (`Some`) or take away the mark a person sees while a capture
    /// runs. The host shows it before the listener starts; the loop changes
    /// it on a pause, a resume and a wake, and takes it away at the end.
    Indicator {
        /// The capture.
        capture: CaptureId,
        /// What it says; `None` takes it away.
        key: Option<harness_senses::capture::IndicatorKey>,
    },
    /// Insert a dictation's text (before `fit`) at the target, then
    /// answer [`CaptureInput::Delivered`](crate::CaptureInput::Delivered)
    /// with the same `generation`.
    Deliver {
        /// The capture.
        capture: CaptureId,
        /// The finish's generation: a cancel makes it stale.
        generation: u32,
        /// The text, cleaned up.
        text: String,
        /// The style it was cleaned up for.
        style: harness_core::capture::Style,
        /// The language evidence, for `fit`.
        evidence: harness_core::capture::Evidence,
    },
    /// Put a dictation's text on the clipboard, then answer
    /// [`CaptureInput::Delivered`](crate::CaptureInput::Delivered).
    Copy {
        /// The capture.
        capture: CaptureId,
        /// The finish's generation.
        generation: u32,
        /// The text, cleaned up.
        text: String,
    },
    /// Live information for the host. Never stored, never replayed.
    Report(crate::Report),
    /// An input could not be taken; nothing was written.
    Refused(Refusal),
    /// The turn closed and nothing more is owed.
    Idle,
}

/// Why an input was not taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A turn is running; for a message, as many as may wait already do.
    Busy,
    /// Nothing is running.
    NotRunning,
    /// Continue is not possible: the reason, for the person.
    ContinueRefused(String),
    /// The session failed and takes no more input.
    SessionFailed,
    /// No such approval, question, call or capture is open.
    NotOpen,
    /// A compaction was asked for and there is nothing to gain.
    NothingToCompact,
}

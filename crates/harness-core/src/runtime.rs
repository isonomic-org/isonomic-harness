// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Codes and fixed texts of the loop, shared by loop, log and host.

/// Error codes the runtime writes into `ErrorInfo.code`.
pub mod errors {
    /// The system text, the tools and the current turn alone pass the
    /// window. Nothing was sent.
    pub const CONTEXT_TOO_LARGE: &str = "context.too_large";
    /// The model server refused the request as longer than its context.
    pub const CONTEXT_OVERFLOW: &str = "context.overflow";
    /// A reply with no text, no call and no refusal.
    pub const MODEL_EMPTY: &str = "model.empty";
    /// Two replies in a row were cut at the output limit with a call.
    pub const MODEL_OUTPUT_LIMIT: &str = "model.output_limit";
    /// The model server could not be reached. Transient.
    pub const MODEL_UNREACHABLE: &str = "model.unreachable";
    /// The model server did not answer in time. Transient.
    pub const MODEL_TIMEOUT: &str = "model.timeout";
    /// The model server is busy or overloaded. Transient.
    pub const MODEL_OVERLOADED: &str = "model.overloaded";
    /// The model server limits the caller's rate. Transient.
    pub const MODEL_RATE_LIMITED: &str = "model.rate_limited";
    /// The stream ended with no finish. Transient.
    pub const MODEL_ENDED: &str = "model.ended";
    /// The model server rejected the request as malformed.
    pub const MODEL_BAD_REQUEST: &str = "model.bad_request";
    /// The model server does not know the model.
    pub const MODEL_UNKNOWN: &str = "model.unknown";
    /// The same call with the same result, five times.
    pub const LOOP_REPEATED_CALLS: &str = "loop.repeated_calls";
    /// The reply text repeated itself while streaming.
    pub const LOOP_REPEATED_TEXT: &str = "loop.repeated_text";
    /// The request could not be built from the log.
    pub const LOOP_HISTORY: &str = "loop.history";
    /// A reply held more than 64 calls.
    pub const TOOL_TOO_MANY: &str = "tool.too_many";
    /// The call was in a reply cut at the output limit.
    pub const TOOL_CUT_OFF: &str = "tool.cut_off";
    /// The call was in a reply that may not call tools (summary,
    /// wrap-up).
    pub const TOOL_NOT_NOW: &str = "tool.not_now";

    /// Every code above, in the order they are listed.
    pub const ALL: &[&str] = &[
        CONTEXT_TOO_LARGE,
        CONTEXT_OVERFLOW,
        MODEL_EMPTY,
        MODEL_OUTPUT_LIMIT,
        MODEL_UNREACHABLE,
        MODEL_TIMEOUT,
        MODEL_OVERLOADED,
        MODEL_RATE_LIMITED,
        MODEL_ENDED,
        MODEL_BAD_REQUEST,
        MODEL_UNKNOWN,
        LOOP_REPEATED_CALLS,
        LOOP_REPEATED_TEXT,
        LOOP_HISTORY,
        TOOL_TOO_MANY,
        TOOL_CUT_OFF,
        TOOL_NOT_NOW,
    ];
}

/// Text of the `system` event with origin `notice` before a wrap-up.
pub const WRAP_UP_NOTICE: &str = "You have used all the steps allowed for this request. Do not call a tool. Tell the person what you found and what is left to do.";
/// Line added to the third identical result.
pub const REPEAT_NOTE: &str = "Note: this is the third identical call with the same result. Calling it again will not help. Do something different or answer.";
/// Result text of a call in a reply cut at the output limit.
pub const CUT_CALL: &str =
    "The reply was cut off before this call was complete. Send it again, shorter.";
/// Result text of a call in a wrap-up or summary reply.
pub const NO_CALL_NOW: &str = "No tool can be called in this reply.";
/// Result text of a sealed call whose tool had started.
pub const OUTCOME_UNKNOWN: &str =
    "The app stopped before this finished; it is not known whether it took effect.";
/// Result text of a sealed call whose tool had not started.
pub const NOT_STARTED: &str = "This call did not start.";
/// Result text of an `ask_user` call the person left for a new message.
pub const MOVED_ON: &str = "The person sent a new message instead of answering; it comes next. Close briefly without asking again.";
/// `turn.end.reason` after two empty replies.
pub const NO_ANSWER: &str = "The model gave no answer.";
/// Message of `loop.repeated_calls`.
pub const REPEATED_CALLS: &str =
    "The model kept repeating the same action, so the turn was stopped.";
/// Message of `loop.repeated_text`.
pub const REPEATED_TEXT: &str = "The model started repeating itself, so the reply was stopped.";
/// Output limit of a wrap-up reply, in tokens.
pub const WRAP_UP_TOKENS: u32 = 256;
/// Longest wait before a retry, and longest accepted retry-after, ms.
pub const RETRY_WAIT_MAX_MS: u64 = 10_000;
/// Wait before the first retry, ms. Doubles for each later retry.
pub const RETRY_WAIT_FIRST_MS: u64 = 500;
/// Bytes of the first message a title request holds, at most.
pub const TITLE_USER_BYTES: usize = 600;
/// Bytes of the first reply a title request holds, at most.
pub const TITLE_REPLY_BYTES: usize = 300;
/// Output limit of a title step, tokens.
pub const TITLE_TOKENS: u32 = 24;
/// A model's title is cut to this many characters, at a word.
pub const TITLE_CHARS: usize = 80;
/// How long a title step may take, ms, before the heuristic title is used.
pub const TITLE_WAIT_MS: u64 = 30_000;
/// Messages that may wait in a session's inbox.
pub const INBOX_MAX: usize = 16;

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the harness sends to a model and what comes back.
//!
//! A [`ModelRequest`] is derived from the log alone and has one canonical
//! byte encoding ([`ModelRequest::bytes`]). Replay compares those bytes.

use harness_core::future::fnv1a64;
use harness_core::*;
use serde::{Deserialize, Serialize};

/// One request to a model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelRequest {
    /// The model id.
    pub model: String,
    /// Request parameters.
    pub params: Params,
    /// The system prompt.
    pub system: String,
    /// The conversation.
    pub messages: Vec<Message>,
    /// Tools offered.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolSpec>,
    /// The last message is an assistant prefix the model continues.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prefill: bool,
    /// Privacy tags the model gateway routes on (`contains_memory`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub privacy: Vec<PrivacyTag>,
    /// The memory revisions that were gone when the request was built:
    /// each stands as `[memory deleted]`. Omitted when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub redacted: Vec<MemoryRef>,
    /// When the request was made: its step's start. Recalled memories'
    /// ages count from it, so a replay gives the same ages. Not encoded.
    #[serde(skip)]
    pub as_of: Millis,
    /// Advice for the model client; never serialised.
    #[serde(skip)]
    pub hints: RequestHints,
}

/// Advice for the model client. Not part of the request's canonical bytes
/// or digest, and not compared by `PartialEq` on purpose: two requests
/// with equal bytes are the same request.
#[derive(Clone, Debug, Default)]
pub struct RequestHints {
    /// How many leading parts (the system text counts 1 when not empty,
    /// each tool 1, each message 1) equal the session's previous reply
    /// request. `None` on the first request built after a load.
    pub stable_prefix: Option<u32>,
    /// Names the server-side cache or slot this request belongs to. At
    /// most 80 bytes of ASCII.
    pub cache_key: Option<String>,
}

impl PartialEq for RequestHints {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for RequestHints {}

impl ModelRequest {
    /// The canonical encoding.
    pub fn bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("request serializes")
    }

    /// A digest of the canonical encoding.
    pub fn digest(&self) -> String {
        fnv1a64(&self.bytes())
    }

    /// The token estimate of this request with no measured rate: each
    /// character by its class, the overheads of messages and tools, and a
    /// 10 percent margin (see [`crate::tokens`]).
    pub fn estimate_tokens(&self) -> u64 {
        self.estimate_with(crate::tokens::Rate::default())
    }

    /// The token estimate with a model's measured rate.
    pub fn estimate_with(&self, rate: crate::tokens::Rate) -> u64 {
        crate::tokens::to_tokens(crate::tokens::request_twelfths(self, rate))
    }
}

/// One message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    /// Who speaks.
    pub role: Role,
    /// What they say.
    pub content: Vec<Part>,
}

/// A message's speaker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// The person (or a parent session, or a wake-up).
    User,
    /// The model.
    Assistant,
    /// Tool results.
    Tool,
}

/// A part of a message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Part {
    /// Text.
    Text {
        /// The text.
        text: String,
    },
    /// Request context the context link added to this turn.
    Context {
        /// The text.
        text: String,
    },
    /// A summary standing in for compacted turns.
    Summary {
        /// The text.
        text: String,
    },
    /// An attachment's extracted text.
    Attachment {
        /// File name.
        name: String,
        /// Media type.
        media_type: String,
        /// Extracted text.
        text: String,
    },
    /// A mention.
    Mention {
        /// What kind of item.
        target: String,
        /// Its id.
        id: String,
        /// Its label.
        label: String,
    },
    /// Structured data.
    Json {
        /// The data.
        value: Value,
    },
    /// A memory revision, by reference. A resolver turns it into the
    /// memory's text; until then the reference itself is sent.
    MemoryRef {
        /// The memory.
        id: MemoryId,
        /// Its revision.
        revision: u32,
        /// Its salted hash.
        hash: String,
    },
    /// A tool call the model made.
    ToolCall {
        /// The call.
        call: CallId,
        /// The tool.
        tool: String,
        /// Its input.
        input: Value,
    },
    /// A tool call's result.
    ToolResult {
        /// The call.
        call: CallId,
        /// How it ended.
        outcome: ToolOutcome,
        /// What the model sees.
        content: Vec<Part>,
    },
    /// A picture, by its blob: only for a model that takes pictures. The
    /// bytes are loaded at request time, never written into a request's
    /// text.
    Image {
        /// The picture in the blob store.
        blob: BlobId,
        /// File name.
        name: String,
        /// Its media type, `image/jpeg` or `image/png`.
        media_type: String,
        /// Its width in pixels, 0 when unmeasured.
        width: u32,
        /// Its height in pixels.
        height: u32,
    },
}

/// What a model streams back.
#[derive(Clone, Debug, PartialEq)]
pub enum ModelEvent {
    /// Answer text.
    Text(String),
    /// Reasoning text.
    Reasoning(String),
    /// A tool call, input as raw JSON text.
    ToolCall {
        /// The tool.
        tool: String,
        /// Raw JSON input.
        input: String,
    },
    /// A fragment of a tool call's input while the model writes it: the
    /// step's call number `index` (counted from 0, in the order the step's
    /// `ToolCall` events come), to `tool`, with `text` appended to its raw
    /// JSON. For the live channel only: the call's `ToolCall` still brings
    /// its whole input, and nothing acts on a fragment.
    ToolInput {
        /// The call's place in the step.
        index: u32,
        /// The tool.
        tool: String,
        /// The appended raw JSON.
        text: String,
    },
    /// The model refused; the text explains.
    Refusal(String),
    /// Tokens used so far by the running request. It may come at any
    /// point of a stream, a failed one included; a later `Usage` or the
    /// `Done` replaces it.
    Usage(Usage),
    /// The reply is complete.
    Done {
        /// Why it stopped.
        stop: ModelStop,
        /// Tokens used.
        usage: Usage,
    },
}

/// Why a model stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelStop {
    /// It finished.
    End,
    /// It called tools.
    ToolUse,
    /// It hit the output limit.
    MaxTokens,
}

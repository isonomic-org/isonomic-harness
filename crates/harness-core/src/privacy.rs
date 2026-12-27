// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Privacy tags a tool's result puts on later requests: screen text and
//! transcripts. The gateway decides where a tagged request may go; the
//! harness only tags.

use crate::PrivacyTag;

/// Tools whose results hold screen text.
pub const SCREEN_TOOLS: &[&str] = &[
    "screen_read",
    "screen_look",
    "screen_act",
    "screen_steps",
    "screen_apps",
    "screen_wait",
    "clipboard_read",
    "terminal_read",
];
/// Tools whose results hold a transcript.
pub const TRANSCRIPT_TOOLS: &[&str] = &[
    "transcript_read",
    "transcript_search",
    "meeting_list",
    "audio_transcribe",
    "media_transcribe",
];

/// The tag a tool's result puts on later requests.
pub fn tag_for_tool(name: &str) -> Option<PrivacyTag> {
    if SCREEN_TOOLS.contains(&name) {
        Some(PrivacyTag::ContainsScreen)
    } else if TRANSCRIPT_TOOLS.contains(&name) {
        Some(PrivacyTag::ContainsTranscript)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // T-PRM-24-1
    #[test]
    fn screen_and_transcript_tools_tag_their_requests() {
        assert_eq!(
            tag_for_tool("screen_read"),
            Some(PrivacyTag::ContainsScreen)
        );
        assert_eq!(
            tag_for_tool("terminal_read"),
            Some(PrivacyTag::ContainsScreen)
        );
        assert_eq!(
            tag_for_tool("meeting_list"),
            Some(PrivacyTag::ContainsTranscript)
        );
        assert_eq!(tag_for_tool("read_file"), None);
        assert_eq!(tag_for_tool("Screen_read"), None);
    }
}

// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `speech` kit: `audio_transcribe`, which turns an audio file in a
//! linked folder into text with times, and `speak`, which says text aloud
//! to the person (`docs/kits-senses.md`).

use super::{field, KitSpec};
use crate::kinds::{Concurrency, Effect, ScopeKind};

/// The scope id `speak` acts on: the machine's speakers, under the scope
/// kind `audio`.
pub const SPEAKER: &str = "speaker";

/// The tools of the `speech` kit.
pub const SPEECH_SPECS: &[KitSpec] = &[
    KitSpec {
        kit: "speech",
        name: "audio_transcribe",
        description:
            "Transcribe an audio file in a linked folder to text with times. Pages by start second.",
        fields: &[
            field(
                "path",
                "string",
                "Folder name, then the path inside it",
                true,
            ),
            field("start", "integer", "Start second, default 0", false),
            field(
                "limit",
                "integer",
                "Seconds to cover, default 300, max 900",
                false,
            ),
        ],
        effects: &[Effect::ReadsPrivateData, Effect::IngestsUntrustedContent],
        concurrency: Concurrency::Serial,
        scope: ScopeKind::Folder,
        core: false,
        since_revision: 14,
    },
    KitSpec {
        kit: "speech",
        name: "speak",
        description:
            "Say text aloud to the person in their chosen voice. Use only when asked to speak.",
        fields: &[field(
            "text",
            "string",
            "Plain text to say, at most 2,000 chars",
            true,
        )],
        effects: &[],
        concurrency: Concurrency::Serial,
        scope: ScopeKind::Audio,
        core: false,
        since_revision: 14,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speech_specs_keep_their_shape() {
        let names: Vec<&str> = SPEECH_SPECS.iter().map(|s| s.name).collect();
        assert_eq!(names, ["audio_transcribe", "speak"]);
        for s in SPEECH_SPECS {
            assert!(s.fields.len() <= 4);
            assert!(s.description.chars().count() <= 140);
            assert!(s.fields.iter().all(|f| f.description.chars().count() <= 40));
            let t = s.tool_spec();
            let schema = serde_json::to_string(&t.input_schema).unwrap();
            assert!(t.name.len() + t.description.len() + schema.len() <= 400);
        }
    }
}

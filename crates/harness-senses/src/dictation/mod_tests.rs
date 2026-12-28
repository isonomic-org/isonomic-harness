// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

/// Rules for a test: no vocabulary, fillers or replacements; the
/// language selected, or unknown.
pub(crate) fn rules(style: Style, language: Option<&str>) -> Rules<'static> {
    Rules {
        style,
        tone: None,
        evidence: match language {
            Some(l) => Evidence {
                kind: EvidenceKind::Selected,
                language: Some(l.to_owned()),
            },
            None => Evidence::unknown(),
        },
        spoken: SpokenLevel::Layout,
        vocabulary: &[],
        fillers: None,
        replacements: &[],
    }
}

// T-DIC-30-2
#[test]
fn voice_input_text_is_shaped_like_chat() {
    let segments = ["um can you check", "the invoice new line thanks"];
    let input = ShapeInput {
        segments: &segments,
        rules: rules(Style::Chat, Some("en")),
    };
    let draft = FitContext::default();
    assert_eq!(
        draft_text(&input, &draft),
        "Can you check the invoice\nThanks"
    );
    // In the middle of a draft it fits like any insertion.
    let after = FitContext {
        before: Some(','),
        ..FitContext::default()
    };
    assert_eq!(
        draft_text(&input, &after),
        " can you check the invoice\nThanks"
    );
}

#[test]
fn shape_runs_the_rules_in_order() {
    let terms = ["Ana".to_owned()];
    let pairs = [(
        "my address".to_owned(),
        "1 Example Road\nSpringfield".to_owned(),
    )];
    let mut r = rules(Style::Sentences, Some("en"));
    r.vocabulary = &terms;
    r.replacements = &pairs;
    let segments = [
        "send it to my address.",
        "scratch that.",
        "tell ana um my address",
    ];
    let shaped = shape(&ShapeInput {
        segments: &segments,
        rules: r.clone(),
    });
    assert_eq!(shaped.text, "Tell Ana 1 Example Road\nSpringfield.");
    assert_eq!(shaped.masked.text, "Tell Ana {{1}}.");
    assert_eq!(shaped.masked.outputs, vec![pairs[0].1.clone()]);
    // Literal: no terms, spoken commands or capitals.
    r.style = Style::Literal;
    let shaped = shape(&ShapeInput {
        segments: &["uh git", "status new line"],
        rules: r,
    });
    assert_eq!(shaped.text, "git status new line");
}

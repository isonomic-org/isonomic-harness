// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

// T-DIC-28-1
#[test]
fn language_evidence_is_strongest_available() {
    let heard = [(Some("de"), 4_000), (Some("de"), 3_000), (Some("en"), 600)];
    let de = evidence_for(None, &heard);
    assert_eq!(
        (de.kind, de.language.as_deref()),
        (EvidenceKind::ModelDetected, Some("de"))
    );
    let fr = evidence_for(Some("fr"), &heard);
    assert_eq!(
        (fr.kind, fr.language.as_deref()),
        (EvidenceKind::Selected, Some("fr"))
    );
    let none = evidence_for(None, &[(None, 5_000)]);
    assert_eq!(none, Evidence::unknown());
    // The most speech wins, not the most segments.
    let en = evidence_for(
        None,
        &[(Some("de"), 300), (Some("de"), 300), (Some("en"), 900)],
    );
    assert_eq!(en.language.as_deref(), Some("en"));
}

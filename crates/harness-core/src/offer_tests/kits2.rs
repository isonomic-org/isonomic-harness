// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `media` and `documents` kits in the offer rule.

use super::*;
use crate::kits::{kit_spec, DOCUMENTS_SPECS, FILES_SPECS, MEDIA_SPECS};

/// Every spec of these kits as a candidate.
fn candidates<'a>(specs: &'a [(ToolSpec, &'static str, bool)]) -> Vec<KitCandidate<'a>> {
    specs
        .iter()
        .map(|(spec, kit, core)| KitCandidate {
            spec,
            kit,
            core: *core,
        })
        .collect()
}

fn specs() -> Vec<(ToolSpec, &'static str, bool)> {
    let all = FILES_SPECS.iter().chain(MEDIA_SPECS).chain(DOCUMENTS_SPECS);
    all.map(|k| (k.tool_spec(), k.kit, k.core)).collect()
}

// T-KIT-01-1
#[test]
fn kits_list_has_media_and_documents() {
    assert_eq!(KITS.len(), 12);
    assert!(KITS.contains(&"media") && KITS.contains(&"documents"));
    assert_eq!(kit_spec("image_read").map(|s| s.kit), Some("media"));
    for name in ["present_files", "artifact_write", "doc_convert"] {
        assert_eq!(kit_spec(name).map(|s| s.kit), Some("documents"), "{name}");
    }
}

// T-KIT-01-2
#[test]
fn media_tools_are_admitted_after_core_tools() {
    let all = specs();
    let kits = ["files".to_owned(), "media".to_owned()];
    let read = [held(Effect::ReadsPrivateData, ScopeKind::Folder)];
    let got = admit(&kits, &candidates(&all), &read, 4);
    assert_eq!(got, ["list_dir", "read_file", "search_files", "image_read"]);
}

// T-KIT-01-3
#[test]
fn documents_without_a_folder_offers_only_artifact_write() {
    let all = specs();
    let got = admit(&["documents".to_owned()], &candidates(&all), &[], 12);
    assert_eq!(got, ["artifact_write"]);
}

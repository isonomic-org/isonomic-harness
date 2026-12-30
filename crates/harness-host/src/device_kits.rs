// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The device services a `MemoryHost` may be given (a picture reader, a
//! document converter, an artifact store) and the kits made over them
//! once the files kit is known.

use harness_core::Clock;
use harness_toolkit::documents::DocumentConverter;
use harness_toolkit::media::ImageReader;
use harness_toolkit::services::ArtifactStore;
use harness_toolkit::{DocumentsKit, FilesKit, MediaKit};
use harness_tools::Kit;
use std::sync::Arc;

/// The services set on a builder; each is optional.
#[derive(Default)]
pub(crate) struct DeviceServices {
    /// What reads pictures.
    pub images: Option<Arc<dyn ImageReader>>,
    /// What converts documents.
    pub documents: Option<Arc<dyn DocumentConverter>>,
    /// Where a session's artifacts are kept.
    pub artifacts: Option<Arc<dyn ArtifactStore>>,
}

impl DeviceServices {
    /// The kits over these services, after `kits`. A kit that works on the
    /// linked folders is made only when the files kit is among `kits`;
    /// the documents kit always is then, as `present_files` needs nothing
    /// else.
    pub(crate) fn kits(self, kits: &[Arc<dyn Kit>], clock: Arc<dyn Clock>) -> Vec<Arc<dyn Kit>> {
        let files = kits
            .iter()
            .find_map(|k| k.as_any()?.downcast_ref::<FilesKit>())
            .map(|k| k.fs().clone());
        let mut made: Vec<Arc<dyn Kit>> = Vec::new();
        let Some(fs) = files else {
            return made;
        };
        if let Some(reader) = self.images {
            made.push(MediaKit::new(fs.clone(), Some(reader)));
        }
        made.push(DocumentsKit::new(fs, self.documents, self.artifacts, clock));
        made
    }
}

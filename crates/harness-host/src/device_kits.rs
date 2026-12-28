// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The device services a `MemoryHost` may be given (a picture reader, for
//! now) and the kits made over them once the files kit is known.

use harness_toolkit::media::ImageReader;
use harness_toolkit::{FilesKit, MediaKit};
use harness_tools::Kit;
use std::sync::Arc;

/// The services set on a builder; each is optional.
#[derive(Default)]
pub(crate) struct DeviceServices {
    /// What reads pictures.
    pub images: Option<Arc<dyn ImageReader>>,
}

impl DeviceServices {
    /// The kits over these services, after `kits`. A kit that works on the
    /// linked folders is made only when the files kit is among `kits`.
    pub(crate) fn kits(self, kits: &[Arc<dyn Kit>]) -> Vec<Arc<dyn Kit>> {
        let files = kits
            .iter()
            .find_map(|k| k.as_any()?.downcast_ref::<FilesKit>())
            .map(|k| k.fs().clone());
        let mut made: Vec<Arc<dyn Kit>> = Vec::new();
        if let (Some(fs), Some(reader)) = (files, self.images) {
            made.push(MediaKit::new(fs, Some(reader)));
        }
        made
    }
}

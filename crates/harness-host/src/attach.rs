// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A message's attachments before anything is logged
//! (`docs/kits-documents.md`): each blob is the sender's, its size and
//! media type are the store's, the pictures keep their limits, and up to
//! five documents get their text from the files kit's reader. A document
//! that cannot be read says so in its text; it never fails the message.

use crate::host::{Inner, Slot};
use crate::types::HostError;
use harness_core::attach::{check_attachments, ImageLimits};
use harness_core::block::attachment_names;
use harness_core::kits::file_kinds::{extension, kind_of, Kind};
use harness_core::*;
use harness_toolkit::files::attach::{folder_id, LABEL};
use harness_toolkit::files::{DocumentReader, Place, Version};
use std::sync::Arc;

/// Documents of one message whose text is filled, in order.
pub(crate) const DOCUMENTS_A_MESSAGE: usize = 5;

impl Inner {
    /// Check the attachments of a message for `slot` and fill the text of
    /// its documents. Each attachment's `bytes` and `media_type` are
    /// replaced by the blob store's before the check and the log. Refusals
    /// are `NotFound` for a blob that is not the app's, and
    /// `InvalidInput("<code>: <text>")` for the pictures.
    pub(crate) async fn take_attachments(
        &self,
        slot: &Slot,
        content: &mut [Block],
    ) -> Result<(), HostError> {
        // Its owner only, and its size and type as the store has them,
        // not as the sender says: the bytes are not read here.
        for b in content.iter_mut() {
            let Block::Attachment(a) = b else { continue };
            let blob = self.deps.blobs.meta(&a.blob).await;
            let blob = blob.map_err(|_| HostError::NotFound)?;
            if blob.owner != slot.app {
                return Err(HostError::NotFound);
            }
            a.bytes = blob.size;
            a.media_type = blob.media_type;
        }
        let attached: Vec<Attachment> = content
            .iter()
            .filter_map(|b| match b {
                Block::Attachment(a) => Some(a.clone()),
                _ => None,
            })
            .collect();
        check_attachments(&attached, &ImageLimits::DEFAULT)
            .map_err(|e| HostError::InvalidInput(format!("{}: {}", e.code, e.message)))?;
        if let Some(reader) = self.files().and_then(|f| f.reader()) {
            self.fill_documents(slot, reader, content).await;
        }
        Ok(())
    }

    /// The text of up to [`DOCUMENTS_A_MESSAGE`] documents with none, read
    /// from the session's `Attachments` folder.
    async fn fill_documents(
        &self,
        slot: &Slot,
        reader: Arc<dyn DocumentReader>,
        content: &mut [Block],
    ) {
        let kinds = reader.kinds();
        let reads = |a: &Attachment| {
            let ext = extension(&a.name).unwrap_or_default();
            a.text.is_none()
                && matches!(kind_of(&a.name), Kind::Document(_))
                && kinds.contains(&ext)
        };
        let earlier: Vec<Attachment> = crate::exec::lock(&slot.lp)
            .events()
            .iter()
            .filter_map(|e| match &e.event {
                Event::User(u) => Some(u.content.clone()),
                _ => None,
            })
            .flatten()
            .filter_map(|b| match b {
                Block::Attachment(a) => Some(a),
                _ => None,
            })
            .collect();
        let mut all: Vec<&Attachment> = earlier.iter().collect();
        let new: Vec<Attachment> = content
            .iter()
            .filter_map(|b| match b {
                Block::Attachment(a) => Some(a.clone()),
                _ => None,
            })
            .collect();
        all.extend(&new);
        let names = attachment_names(&all).split_off(earlier.len());
        let mut left = DOCUMENTS_A_MESSAGE;
        let slots = content.iter_mut().filter_map(|b| match b {
            Block::Attachment(a) => Some(a),
            _ => None,
        });
        for (a, name) in slots.zip(names) {
            if left == 0 || !reads(a) {
                continue;
            }
            left -= 1;
            let place = Place {
                app: slot.app.clone(),
                folder: folder_id(&slot.id),
                label: LABEL.into(),
                read_only: true,
                path: name,
            };
            let version = Version(a.blob.as_str().to_owned());
            a.text = Some(match reader.extract(&place, &version).await {
                Ok(doc) => doc.text,
                Err(e) => format!("[{} could not be read: {}]", a.name, e.message),
            });
        }
    }
}

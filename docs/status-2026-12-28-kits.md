# Status, 28 December: other kits

Moved from `status.md`.

## 2026-12-28: other kits (package 10)

Built: schema revision 11 (`width` and `height` on an attachment, the
`feedback` event); the `media` kit (`image_read`, `ImageReader`,
`FakeImages`, its suite) and the `documents` kit (`present_files`,
`artifact_write` over the existing `ArtifactStore`, `doc_convert`,
`DocumentConverter`, `FakeDocuments`, its suite), both made by the host
beside the files kit; attachment limits on `send`, document text for
attachments, `ModelCaps.vision`; `now` with a zone; `notify` and the
host's own notices; feedback; read aloud; `render_input` for connection
cards. See `kits-documents.md`.

Deviations:

- `QUIET_CHANGES` and `ARTIFACTS_SCOPE` are public constants in
  `harness_core::kits::documents`; `harness_core::attach::size_text` is
  public (re-exported by the documents module).
- `artifact_write` renders to 400 bytes, not 399.
- A vision model is told about `Part::Image` (`ModelCaps.vision`), but
  sending the picture bytes is left to package 11.
- `doc_convert` is always listed and answers `documents.no_worker`
  without a converter; its 120 s limit is the host's deadline (result
  `tool.timeout`, worker killed through `Kit::stop`).
- `notify`'s default title and the host notice heading are the app id:
  neither `ToolCtx` nor the host holds a session title or display name.
- `notify` is refused in plan mode, like `artifact_write` (both are in
  `QUIET_CHANGES`); the plan allows it at every level and in any flags.
- The `notify` spec is pinned at 321 bytes in a toolkit test, not in the
  core spec snapshot (it is a session tool, not a kit spec).
- `record_feedback` returns seq 0 when it is held behind an open step.
- `render_input` lists fields in name order (values keep keys sorted);
  it is not yet drawn on the `connection_act` card, which has no scope
  to carry it. The `list_text` footer of package 03 is kept.
- Tests adapted to the code as it is: T-KIT-11-4 (through
  `GrantAnswer::Ask`), T-KIT-07-3 (a pdf), T-KIT-21-2 (the existing
  footer), T-KIT-21-3 (`tool.input` and `tool.cut`), T-KIT-22-3
  (`runtime::OUTCOME_UNKNOWN`), T-KIT-29-1 (approval remembered once;
  operations have no scope), T-AGT-21-1 to 21-3 (8 paths, the
  `files.not_found` and `documents.too_many` codes).
- New fixtures `media-attach-image` and `documents-artifact` are in the
  rerun skip list.
- The first Documents commit was not fmt-clean; the next one fixes it.
- Review fixes: `present_files` refuses paths in two linked folders
  with `files.cross_folder` (the plan names no code; the grant is judged
  on one folder). `send` replaces an attachment's `bytes` and
  `media_type` with the blob store's instead of refusing a mismatch (the
  plan has no code for one). `doc_convert` refuses a read-only folder or
  a protected new file (`files.read_only`, `files.protected`) after the
  pair check and before `stat`; the converter suite gains
  `convert_refuses_a_protected_target`. `notify` is offered through a
  host kit, `harness_toolkit::notify::NotifyKit` (kit name `notify`,
  interactive sessions only), and its title is made one plain line.
  The extension table of media types is
  `harness_core::kits::file_kinds::media_type_of`, shared by
  `present_files` and `image_read` (`tif` is now `image/tiff`).
  `record_feedback`, `list_feedback` and `read_aloud_plan` refuse the
  shell with `Unauthorized`. T-KIT-29-1 still checks an approval
  remembered once: the engine offers no session answer for
  `connection_act` (package 03 keys it by connection and operation).

API changes other repositories must follow: `ModelCaps.vision`;
`Attachment.width` and `height`; `Deps.notifier` (a new field: struct
literals must name it); the host calls `record_feedback`,
`list_feedback` and `read_aloud_plan`; the services `ImageReader`,
`DocumentConverter` and `Notifier`; `LocalZone::{offset_of, zones}`
(with defaults).

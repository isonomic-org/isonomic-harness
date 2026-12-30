# The media and documents kits, notices and feedback

Two kits over the host's `FileSystem`, one session tool, three services
the engine implements and the host calls around them. The frame (offer,
verdicts, remembering) is in `kits.md`; the files kit, whose paths and
`DocumentReader` these kits reuse, is in `kits-files.md`.

## Specs

Specified in `harness_core::kits::{MEDIA_SPECS, DOCUMENTS_SPECS}` and
`harness_toolkit::notify::NotifyTool`, all since revision 11. `*` marks a
required field. P reads private data, U ingests untrusted content, M
modifies data.

| Tool | Kit | Fields | Effects | Scope | Bytes |
| --- | --- | --- | --- | --- | --- |
| `image_read` | `media` | `path`*, `region` (`x1,y1,x2,y2`) | P U | folder | 305 |
| `present_files` | `documents` | `paths`* (1 to 8, one a line), `note` | P | folder | 295 |
| `artifact_write` | `documents` | `title`*, `kind`*, `text`*, `artifact` | none | session (`artifacts`) | 400 |
| `doc_convert` | `documents` | `path`*, `to`*, `sheet` | P M | folder | 397 |
| `notify` | `notify` | `title`, `text`* | none | none | 321 |

`artifact_write` and `notify` declare no effect yet change what the
person sees: `harness_core::kits::documents::QUIET_CHANGES` names them,
plan mode refuses them and a helper is never given them.

## Pictures (`media`)

`MediaKit::new(fs, reader)` with an `ImageReader` (`None`: every read
answers `media.no_reader`). `image_read` checks the file's size first (over
20 MiB: `media.too_large`), then asks the reader for its facts: size in
pixels, the text found in it, and a stored copy (`ImageSource`) a model
that can see (`ModelCaps.vision`) is sent as `Part::Image`. The text is
marked as outside content. `region` crops in picture pixels
(`media.bad_region`). Codes: `media.not_image`, `media.too_large`,
`media.no_reader`, `media.bad_region`. Fake: `FakeImages`; suite:
`media::contract` (`ImageBench`, 8 cases, 2 real-only).

On `send`, each attachment's `bytes` and `media_type` are the blob
store's, whatever the sender said, before the picture limits are checked
and the message is logged.

## Deliverables and conversion (`documents`)

`DocumentsKit::new(fs, converter, artifacts, clock)`; the host makes it
whenever a files kit is present (`device_kits.rs`).

- **`present_files`** hands up to 8 files as cards at the end of the turn,
  at most 16 a turn (`documents.too_many`), each named with its size and
  media type (`file_kinds::media_type_of`). All are in one linked folder,
  the one the grant is judged on (`files.cross_folder`).
- **`artifact_write`** keeps a titled document in the session's
  `ArtifactStore`: at most 32 a session and 50 versions each. A new one
  gets an id; `artifact` updates one, and the kind may not change
  (`documents.kind_changed`). The list is rebuilt from the log on open.
  Without a store: `documents.no_store`.
- **`doc_convert`** converts through a `DocumentConverter` into a new file
  beside the source (`notes.pdf`, then `notes (2).pdf`); it never replaces
  one, and the new file is one undoable change. A workbook to `csv` needs
  `sheet` when it has several (`documents.sheet_needed`,
  `documents.no_sheet`). A conversion has 120 s: at the host's deadline
  the kit's `stop` kills the worker and the result is `tool.timeout`.
  Without a converter every call answers `documents.no_worker`. A
  folder linked for reading only, or a new file at a protected place, is
  refused before any approval (`files.read_only`, `files.protected`), as
  `write_file` does. Fake: `FakeDocuments`; suite: `documents::contract`
  (`ConvertBench`, 12 cases, 3 real-only).

Other codes: `documents.bad_input`, `documents.bad_kind`,
`documents.bad_pair`, `documents.failed`, `documents.no_name`,
`documents.not_file`, `documents.timeout`, `documents.too_large`.

## Notices

`notify` posts a desktop notice through a `Notifier`
(`MemoryHostBuilder::notifier`, `Deps.notifier`): not while the person
is looking at the app, one a turn and six in any hour per session
(`notify.too_often`), text up to 200 characters and title up to 60,
the title one plain line defaulting to the app's id (`notify.blank`,
`notify.too_long`). `Allowance` keeps the count. The host's `NotifyKit`
offers the tool to interactive sessions only, never to a helper or a
session a wake started, and lets a purged session's count go. Fake:
`FakeNotifier`; suite: `notify::contract`. With a notifier the host also
posts on its own when a turn longer than 60 s finishes and when a
session needs an answer; never for a helper.

## Time

`now` takes an optional `zone` (a named zone); `LocalZone` gains
`offset_of` and `zones` with defaults, `ZoneTable` is the test zone list,
and an unknown name lists the close ones.

## Feedback

`Host::record_feedback(caller, session, message, rating, note,
category)` appends `feedback` (revision 11) about one assistant message;
the latest per message counts. `Host::list_feedback` returns
`FeedbackNow`. The owner only: the shell is `Unauthorized`, another
app `NotFound`. The event never reaches a model request. Codes:
`feedback.not_assistant_message`, `feedback.note_blank`,
`feedback.note_too_large`.

## Read aloud

`Host::read_aloud_plan(caller, session, message)` returns `ReadAloud`:
the reply as plain speech text (`harness_core::speech_text`), its
segments and an estimate in milliseconds. It appends nothing. The owner
only, as feedback.

## Connections

`harness_core::input_view::render_input(schema, input)` lists an
operation's fields for an approval card, one line each. A send whose
outcome a restart cut off ends as `runtime::OUTCOME_UNKNOWN` and is not
sent again; an approval of one operation does not cover another.

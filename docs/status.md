# Status

Newest first. Every deviation from the Milestone 0 plan is stated here.
Entries for the Milestone 0 crates (step 0 through harness-host) are in
`status-milestone-0.md`; later entries are in `status-2026-11-15.md` (15
November and before), `status-2026-11-16.md`, `status-2026-11-28.md`
(27 to 29 November), `status-2026-12-06.md`, `status-2026-12-07.md`,
`status-2026-12-08.md`, `status-2026-12-09.md` (the earlier entries of
9 December), `status-2026-12-09-late.md` (the later ones),
`status-2026-12-13.md` (the memory and component entries of 13 December)
`status-2026-12-14.md` (14 December and the later entries of 13
December), `status-2026-12-23.md` (23 December),
`status-2026-12-27.md` (the fixes #178, #181 and #182 of 27 December)
`status-2026-12-27-tools.md` (the other entries of 27 December) `status-2026-12-28.md` (the memory entries of 28
December) and `status-2026-12-28-agents.md` (agents, package 09).


## 2026-12-28: computer use (package 11)

Built: schema revision 12 (`step.start.vision`); the `computer` kit
(`harness_senses::screen`: `Desktop`, `ComputerKit`, `ScriptedDesktop`,
the contract suite and its canaries, nine tools) and pictures sent to a
model that reads images (`harness_log::pictures`). Fixtures
`senses-screen`, `senses-picture` and `senses-picture-vision`, all three
in the rerun skip list. See `kits-computer.md`.

Deviations:

- Reused instead of added: `privacy::SCREEN_TOOLS` (no `SCREEN_TEXT`),
  the senses error codes, the `contains_screen` tagging of
  `history/outside.rs` (no `pictures::has_screen`), and package 10's
  `ModelCaps.vision` and `ScriptedModel::with_vision`; the caps reach
  `Config` in `start.rs`.
- `Part::Image` keeps package 10's `width` and `height` beside `name`.
  An image part counts 0 as a part and 1,200 tokens once per request
  that keeps it; the view adds the kept ones per reply step.
- New `PrefixReason::Pictures`: an older picture leaving the request is
  a known change of its leading part.
- A point needs the app's latest view as well as its picture (`Read the
  window first, then look at it.`). A drag's `to` point shows as "a
  point in picture pN". `clipboard_write` does not count toward the 30.
- `ComputerKit::stops_calls` is true. In the fake, a later step of a
  batch with no element goes on in a window that changed (rule 30.5).
- On the Intel profile the 2 KiB spec budget leaves `screen_wait` out:
  a budget of 4 offers three tools there (the core test of `admit`
  still gives four).
- Reading tools' cards (strict) do not resolve the app: an excluded app
  read in strict asks, then refuses.
- T-CMP-27-3 is a host test (`computer_turn.rs`, a restart); the testkit
  test checks the tag on every fixture request instead.
- `senses-screen` and `senses-picture` are revision 4 (framed sessions).
  The fixtures are written by hand from the kit's results over the host
  tests' desktop; the region picture's text is given in p1's pixels.
- Extra public items: `PictureAsk::region`, `fake::Win::new`,
  `ScriptedDesktop::{value, running}`, `screen::contract::{NOTES, KEYS,
  wait}`, the testkit's `Ctx.vision` and fixture functions.
- `screen/lists.rs` holds system identifiers of other makers' apps, as
  the plan's lists do.
- The first host test commit was not clippy-clean; the next fixes it.
- Fix round 1. A picture's attachment text is escaped and starts with
  the first line of rule 27.1, and a request frames and defuses the
  attachment text of a tool that takes in outside content as it does
  the result's text (`view/live.rs`); only the two picture fixtures'
  requests change. A batch's meta `ran` counts the failed step as the
  live count does (rule 30.6), and the new meta key `failed_code` lets
  `Kit::open` find the latch of a batch that stopped after a step ran
  (rule 28.6 reads only an error result). The first line is one
  constant, `harness_core::kits::computer::READ_FROM_SCREEN`.
- `senses-screen` puts the blocked key in the batch's reply and the
  latched click in the stopped action's reply, with shorter texts, to
  stay under the 20,480-byte limit.

API changes other repositories must follow: `step.start.vision`
(revision 12); `harness_loop::Config.vision` (struct literals must name
it); `Part::Image.name`; the engine implements `Desktop`, registers
`ComputerKit` and calls `changed` and `restore_clipboard`.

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

## What is left, in priority order

"Design" is "Tool kits: architecture v0.3", which is not in this
repository. "Review" is `docs/architecture.md` on the branch
`docs/architecture-review` (not merged). [nm] marks a change to the
session event schema or the SDK wire.

1. **Other repositories follow this revision**: the lists under
   13 December below. Until isonomic-sdk carries a user-action token
   on `questions.answer`, a host on this revision refuses every answer;
   until it carries one on `tools.result`, every ask answer with values.
2. **State that survives a restart, what is left**: the catalog text in
   `session.start` [nm]. `list_sessions` still reads all of an owner's
   rows, a page at a time, to order them by last change; ordering and
   filtering in the store is not built.
3. **Shell kit, what is left**: the engine's backends implement the new
   `ExecBackend` methods and run `shell::contract` with real commands
   (the cases that need real processes or confinement are skipped on the
   fake and counted); the shell's view of the person's process controls
   and of `Update::Output`; a preset that names `shell` in `[kits]` is the
   app's.
4. **Web and browser kits, what is left**: the engine's services keep
   the rules marked as the service's in `docs/kits-web.md` and
   `docs/kits-browser.md` and run the three suites; isonomic-sdk carries
   the `browser.*` and `web.set_deny` calls; no built-in preset names
   `web` or `browser` yet. File attach, saved sign-ins, page pictures,
   the network view and local addresses by grant are not built.
   **Spec size, over the limit**: the check in harness-core
   `tests/specs.rs` holds the kit and skill specs at their size so none
   grows; they need shortening (which changes the fixtures' bytes).
5. **The component catalog in the system text** (#69) [nm]: the harness
   takes it as `components` on creation (13 December, below); isonomic-sdk
   must carry it on `sessions.create`, and the app must send it.
6. **Runtime, what other repositories owe**: `docs/requests.md`, first
   entry. The built-in `chat` preset keeps `limits.wrap_up` off.
   Follow-ups here: a closing reply stopped for repeating itself can
   still be continued; stopping a session during its title step leaves it
   untitled; without summaries, an overflow whose request the estimate
   says fits ends the turn instead of leaving old turns out.
7. **Faults and untrusted content, still open**: a personal skill's
   name, in the catalog section or in a refusal that lists the offered
   skills, does not set the untrusted flag; loading it does. To check:
   whether a session that failed on a store write still lists the
   approval or question that was open (nothing on that path clears
   them; a decision or an answer then gets `SessionFailed`).
8. **Agents as principals with their own grants** (`docs/requests.md`,
   from isonomic-id): open, not started.
9. **Coupling**: a specs crate out of harness-core [nm]; the `Deps`
   fields `files`, `skills`, `web` and `exec` go once nothing names them.
10. **Memory, what is left**: the report row "memory block over 2,000
    memories", not yet timed on macOS; containers named from the
    session (the tools take `container`, the session sets none); child
    sessions of a delegation, which have no memory of their own until
    they exist; memory off for one chat, which must outlast a restart
    (a `session.start` field [nm]); `remove_app` leaves the app's and
    its agents' memory (the shell's `memory_reset` deletes it); replies
    naming the memories they used [nm]; drafting memories from finished
    sessions and a scheduled tidy, which wait for autonomous sessions;
    searching past sessions.
11. Milestone 0 gate items still open in `PROGRESS.md`: the schema freeze
    (9), and the report and smoke runs on the Intel Mac (12, 13).
12. **Permissions, what is left**: the fixture `permissions` and the
    tests that read it (T-PRM-02-2, 02-3, 22-3, 24-2), once the request
    context carries the screen, instructions and transcript tail; the
    shell's cards for `policy.*` refusals and the Activity view of the
    new audit kinds.
13. **Files, what is left**: the engine's service and reader run the two
    suites; the app shows `session_changes` and the Undo control.
14. **Agents, what is left**: the host's helpers and steps 10, 11 and
    13 to 17 of package 09 (`status-2026-12-28-agents.md`).
15. **Other kits, what is left**: the engine implements `ImageReader`,
    `DocumentConverter` and `Notifier` and runs the three suites (the
    real-only cases are skipped on the fakes); picture bytes to a vision
    model (package 11); T-KIT-05-1 to 05-3 (package 13).

## 2026-12-13 — What other repositories must follow at this revision

The entries below, of 7 and 9 December, are in main together as of this
date. They change the session event schema by one optional field
(`limits` on `session.start`), three tool specs of the files kit, and
the host API. Each item stays open here until the code it names
follows.

For the engine:

1. **`Deps.presets: Arc<dyn PresetStore>` is required**: `put` (owner,
   id, version and text, in place of any record of that version: it is
   written again only after a `put` that failed or was dropped, and a
   dropped one must not land after a later `put` of that version or
   after a later `remove` of its owner), `list` (every record, any
   order) and `remove(owner)` (every record of one app; one that failed
   or was dropped may have deleted some, and must not delete a record
   put after it), over storage that outlasts the process.
2. **`SessionStore::get_meta` is required, and `list_meta` takes
   `after` and `limit`**: rows in ascending order of session id, only
   those after `after`, at most `limit`; an empty page when there are
   no more.
3. **`ScopeResolver`**: user-action tokens are bound to one pending
   approval, session and decider, spent by the first `true`, void once
   the approval is no longer pending, and opaque. The new required
   `verify_answer_action` does the same for an open question. Run
   `harness_host::user_actions::contract`, and pass the token from the
   wire call to `answer_question`.
4. **`FileSystem::write(at, text, append, expect, by)`** and
   `write_with(at, text, append, expect, by, keep)`: with `Some(text)`,
   write only if `read` would return exactly that text for the file now
   (line endings and a byte order mark included), checked and written
   as one step; an append adds to that text. Else refuse with
   `files.changed`, change nothing and keep nothing for undo (a file
   that is gone is changed too).
5. **`FileSystem::changes(app, session, max)`** (provided; by default
   it lists none, and the chat can undo nothing): this session's
   changes that are not undone, newest first, each `Undoable`,
   `Blocked(path)`, `NotKept` or `Conflict(path)` as `undo` would then
   act; and `keep` honoured in `write_with`, `rename_with` and
   `trash_with` (a change told to keep nothing is listed `NotKept` and
   its `undo` is refused with `files.not_undoable`). `files::contract`
   checks 4 and 5.
6. **`Deps` gains `kits: Vec<Arc<dyn harness_tools::Kit>>`**. `files`,
   `skills`, `web` and `exec` still work and are deprecated in their
   docs only; their kits come before those in `kits`. To move: put
   `FilesKit::new(fs)`, `SkillsKit::new(store)`, `WebKit::new(egress,
   search)`, `Arc::new(BrowserKit::new(surface))` and
   `ShellKit::new(exec, grants)` in `kits`, in that order.
7. **`harness_toolkit::services::MemoryStore` and `FakeMemory` are
   gone**: the engine's store implements `harness_memory::MemoryStore`
   and `MemoryResolver` and runs `harness_memory::contract::run`.
8. **`Host::remove_app(caller, app)`** (additive) for an app that is
   removed; `purge` keeps the app's presets.

For isonomic-sdk:

9. **`questions.answer` carries a `user_action` token** (requested in
   isonomic-sdk#142), minted for an open question as
   `approvals.user_action` is for an approval; the testkit mints with
   `MemoryHost::answer_action`. Code that minted an approval token
   before its approval was pending, reused one, or built one from the
   ids now gets `MissingUserAction`.
10. **`HostError::PresetMissing(PresetRef)`** is a new variant: map it
    where host errors become wire errors. `put_preset` refuses an app's
    preset under a built-in's id (`InvalidPreset`, an `id` diagnostic).
11. **`SessionStart.limits`** is a new field (`StartLimits`). Code that
    builds a `SessionStart` names it; a reader of logs may ignore it.
12. **Additive**: `create_session_at` and `session_preset`
    (isonomic-sdk#125); `MemoryHost::builder()` (`.kit`, `.model`,
    `.profile`, `.clock`, `.config`, `.build`; the `with_*`
    constructors stay); `MemoryHost` gains `memory` and `presets`.

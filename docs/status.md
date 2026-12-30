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
December), `status-2026-12-28-agents.md` (agents, package 09),
`status-2026-12-28-kits.md` (other kits, package 10),
`status-2026-12-28-computer.md` (computer use, package 11) and
`status-2026-12-28-senses.md` (the screen in a turn and audio,
packages 12 and 13).

## 2026-12-28: dictation into any app (package 14)

Built: the dictation types and revision 15 (`capture.delivered` in
full, `capture.redacted`, `ready_ms`, `empty`, `evidence`); the text
rules (join, terms, spoken commands, taking back, replacements masked,
clean-up, styles and tone, fit, the guard on a model's clean-up); the
key machine and `KeyPort`; `TextSink` with its method ladder, paste
rules and key strokes, the fakes and both contract suites; the finish in
the loop (target, rules or a fresh clean-up turn, delivery, cancel,
countdown, silence limit); the host's typing, paste last, the history,
lock, removing a dictation's text, the composer's text; the built-in
`dictation` preset and the `[capture]` keys; `docs/dictation.md` and
`docs/host-api-senses.md`.

Deviations:

- `senses-dictation` did not exist before this package; both dictation
  fixtures are new, and `dictation` (revision 3) is unchanged. The
  removed dictation of `capture.redacted` is a second capture of
  `senses-dictation`, so every event type has a fixture.
- A removed dictation's `transcript` holds an empty `text`, so the
  schema's `minLength` on it is dropped (the plan's redaction needs it).
- Fit rule 7.23.3 lower-cases the first word only after `,`, `;` or
  `:`, not after a letter or a digit, so a new sentence after one with
  no mark keeps its capital.
- The fakes keep their own timeline (`ScriptedSink`, `ScriptedKeys`);
  `reads_at` times count from the chord. The sink bench moves the focus
  with `move_focus` (the plan's `set_focus`).
- `delivers` is a field of `CaptureRequest` only.
- The clean-up's deadline counts from when its turn was queued.
- The event payloads are named `CaptureDelivered` and `CaptureRedacted`
  (the plan's `Delivered`, `Redacted`); `FOCUS_WAIT_MS` (5 s) and
  `TYPING_WAIT_MS` (30 s) of the loop are kept.
- The sink comes in `SensesKit::new(listener, sink)`: there is no
  `Deps.sink` or builder `.sink`.
- The start still refuses a secure field in front (the earlier rule).
- A fresh turn's start and end count as `PrefixReason::Dropped` (no new
  reason). The clean-up request is framed as outside content, as every
  capture turn's is.
- `ModelCaps` rates reach the loop through `Config.polish_rates`.
- The capture's terms are not in the log: the host keeps those of a
  session's latest 16 speech captures, for the composer's text and
  paste last; past those, the text is shaped without terms. The age for
  `too_old` is counted from the first delivery.
- A tool call in a clean-up's reply runs nothing and is not recorded as
  a call: the step is one failed attempt, the turn ends `failed`, and
  the rules' text goes in with `polish_fail: error`.
- A turn marked fresh is never a source of the session's title (model
  or heuristic), so removing a dictation leaves no title made from it.
- The host judges the focus read it types at again (secure field,
  protected app, no field), as the loop may have judged another read.
- The engine-stop seal reuses `harness_log::capture::unfinished`.
- T-DIC-14-1, 15-3, 16-3, 17-3, 18-1 and 37-1 are rows of
  `sink::contract`, named so; T-DIC-22-3 is an eval for package 16; the
  V2 and V3 rows are not written.

Breaking for other repositories: `harness_senses::sink` and `dictate`
remain as deprecated paths to `dictation::sink` and `dictation`, and
the root re-exports stay, but with the new shapes (`Focus`, `Inserted`,
`TextSink`, `ScriptedSink`, `sink::contract`, `dictate::{join, polish,
deliverable}`, `dictate::Style` as `harness_core::capture::Style`);
`sink::Target`, `sink::contract::Move`, `dictate::{join_said,
ends_line, FILLERS, REAL_REPEATS}` are gone; `CaptureInput`
`Focused`/`Typing` are gone and `Output::Deliver` changed; the
listener `Bench` has new required methods; `CaptureRequest.delivers` and
`needs()` changed; `ModelCaps` gained two fields; `user_actions::Target`
gained `Redeliver`; `SessionStore::replace` (with a default). Behaviour:
a dictation starts without a sink (its text is kept); a slow or failed
focus read no longer refuses the start; a cancel while finishing is
`cancelled` and a discard after the hand-over is ignored; unfinished
typing is `refused` with `typing.unfinished`, not `unknown`; an
interrupted dictation is sealed `kept`; no sound within 2 s fails the
capture; 30 s of silence stop a dictation or spoken message; a spoken
message lasts 2 minutes at most; a fresh turn is left out of later
requests.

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

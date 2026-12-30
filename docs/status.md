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
`status-2026-12-28-kits.md` (other kits, package 10) and
`status-2026-12-28-computer.md` (computer use, package 11).


## 2026-12-28: audio and speech (package 13)

Schema revision 14 (`docs/schema-revisions.md`). Captures hear the
microphone and the computer's sound, write their gaps, sleep and pauses,
show a mark while they listen, and a meeting becomes a turn of its own;
the `speech` kit transcribes audio files and speaks; replies are read
aloud on a speaker (`docs/captures.md`, `docs/kits-speech.md`).

Deviations from the plan, where the code as it was wins:

- The loop keeps the capture state machine (`harness-loop/src/capture`);
  there is no `harness_senses::capture::Machine` or `Act`.
  `capture.start` is written before the listener starts and the mark is
  set right after it, not before: a mark that fails writes
  `capture.start` and `capture.end` (`failed`, `senses.unavailable`).
- Kept: the drain wait (2 to 20 minutes, not 45 s), the longest
  dictation (20 minutes, not 120 s), `Heard::Ended(EndReason)`,
  `CaptureStop`, `role` as a string, `start_capture` answering the
  `CaptureId` and taking the token by value, `list_captures(caller)`.
  `ready_ms` is not enforced; there is no `Output::CaptureDone`.
- Speech text, its estimate and segments are the existing
  `harness_core::speech_text` (no `speech/read.rs`), so the weights are
  its own (150 for a clause mark).
- `audio_transcribe` writes times with `transcript::render::clock`, so
  an hour reads `1:02:10`, not `01:02:10` (T-AUD-29-1, T-KIT-05-1). A
  capture that has the speech worker makes it `speech.busy` (T-KIT-05-3);
  the default page is 300 s, at most 900 (T-KIT-05-2 is adapted). The
  file path given to the worker is the folder's label and the path in
  it. A path in no linked folder is `files.not_linked`, the files kit's
  code.
- `speak` follows contract C7: scope `audio:speaker`, no declared
  effect, no `speech_output` switch, no `room`/`call` scope ids. It is
  offered whenever a speaker is there; no voice is `speech.no_voice` at
  the call (the voices are only known asynchronously).
- `MemoryIndicator` is in `harness_senses::capture`, not the host. The
  listener, mark and speaker come through `SensesKit` and the builder,
  not new `Deps` fields.
- `read_aloud` is for the owning app (as `read_aloud_plan`), not the
  shell. A message that is not an assistant reply is `NotFound`.
- A capture turn is always private and untrusted; its requests frame the
  transcript as outside content (`transcript`).
- Privacy (review round 1): a final that starts inside a pause, or after
  the stop (a dictation keeps a 600 ms tail), is dropped, not written;
  the drain stays 2 to 20 minutes. A resume checks the grants before it
  spends the person's token (AUD-28.2 asks the other order). A capture
  sealed as interrupted on load is cancelled at the listener and its mark
  cleared, again at each tick until that works.
- The listener contract has 20 cases and the speaker contract 8; both
  report through `contract::Tally` (no `Report`), `CASES` stays a
  `usize` beside `names()`. `ScriptedListener` runs on a virtual clock
  (`pass`). The two-source and pause cases fall back to one source when
  the system source is absent. The tests are in `tests/listener.rs` and
  `tests/speech.rs`, not `speaker.rs`/`speech_tools.rs`; T-AUD-01-4 is
  `listener_without_ended_is_cut_off_after_its_drain` (the drain is not
  45 s).
- `text::shows` is `!safe::is_hidden`, so U+FE0F (emoji style) still
  shows. `audio_transcribe` text goes through `transcript::clean`, and
  its paths through `Place::readable` (no version-control metadata).

Public items not in the plan: `harness_loop::Opened`,
`CaptureInput::{Fail, Finish}`, `Output::Indicator`,
`CaptureDelta::{trouble, queued_ms}`, `CapturePhase::Paused`,
`CaptureEnd::new`, `Session::set_finisher`,
`harness_senses::capture::{MemoryIndicator, Shown}`, the third argument
of `SensesKit::new` and `SensesKit::indicator`,
`ScriptedListener::{calls, with_status}`, `speech::{voice,
ScriptedSpeaker::{held, finish, spoken, calls}, SpeechKit::speaking}`,
`harness_host::{StopInput, FolderAudio, ReadPhase, SpeechUpdate}`,
`Update::Speech`, `Host::{read_aloud, stop_reading, voices, set_voice}`,
`MemoryHostBuilder::speaker`, `user_actions::Target::Resume`,
`Recorder::capture_turn`, `fixtures::{senses_meeting,
MEETING_TURN_TEXT}`, and the preset's `CaptureSettings::{partials,
avoid_bluetooth_input, echo_cancel, vad_start, vad_end}`,
`harness_senses::{Hearing, HearingHold}`, `SensesKit::hearing`,
`SpeechKit::hearing`, `transcript::clean`, `Place::readable`,
`harness_core::contract::drive`, `speech::contract::Bench::pass`,
`ScriptedListener::{queued, ready_after, swallow_stop, marker, planted,
pass, elapsed, decode_now}`, `listener::contract::{check, run_case,
names}` and `speech::contract::names`.

What other repositories must follow: `SensesKit::new` takes the mark
(`Option<Arc<dyn Indicator>>`); without one nothing listens.
`stop_capture` takes a `StopInput`. The listener contract's `Bench` has
`say`, `unplug`, `file` and `ran` to write; a `Speaker` refuses an
unknown voice at `speak`. `Update` has the variant `Speech`,
so an exhaustive match needs an arm for it. A reader of logs accepts
revision 14.

New fixture: `senses-meeting` (16 events, 3,806 bytes; skipped by
`replay --rerun`, as the other capture fixtures). No existing fixture's
bytes or request digests changed.

Left out: T-LIV-22-2, T-LIV-22-3 and the `senses-call-screen` fixture
(they need package 15's meetings kit); T-AUD-32-4 (asks for a call
scope that contract C7 removed);
the speak tool's `room`/`call` verdict rows of T-AUD-32-2 (replaced by
C7's single scope).

## 2026-12-28: the screen in a turn (package 12)

Built: schema revision 13 (`screen?`, `screen_skipped?`,
`screen_failed?` on the context record; `glances?`, `paused_ms?` on
`capture.end`); the glance, its cut part, redaction, the watch's pacer
and ring (`harness_senses::watch`), the watch contract suite and its
canaries; `[context] screen` and `[capture] screen_watch_max`; the
screen watch as a capture in the loop; the host calls of `screen.md`;
fixture `senses-glance` (in the rerun skip list); the report row
`screen_context`.

Deviations:

- `RequestContext.screen` is boxed; `screen_line` (never written) carries
  a failed glance's line to the loop. The title and the selection are
  redacted too. The part is marked by its header, its lines escaped and
  defused (`frame::defuse`, then every character `text::shows` says is
  hidden dropped), with no outside-content frame lines. The
  `App:` line and the two-line form quote the app's name
  (`App: "<name>". Window: "<title>".`).
- The loop's capture input gained `Paused` and `Watched` instead of the
  plan's shape; the loop's `CaptureInfo` has `paused_until`; the limit is
  `harness_loop::limit_due`. Flags come from each event as it is written
  or loaded, not from separate functions.
- An unchanged screen is written in two lines only when its last full
  part is within the turns a compaction keeps and no compaction is
  asked for; otherwise in full.
- `Deps.desktop`, when absent, falls back to the computer kit's desktop
  (`ComputerKit::desktop`). `start_capture`, `stop_capture` and
  `list_captures` keep their signatures. The capture id is predicted
  before the helper is asked to watch.
- No grant change reaches the host: it sees a withdrawn screen grant on
  its next input, quick-ask glance, `screen_read {ago}` or watchdog
  tick, and then ends the watch as `revoked` (the desktop first, which
  drops the ring, and the held glance). A grant switched off and on
  again between two of these is seen by a count the grant store keeps:
  `Grants::revoked` (new, default 0, so an engine that keeps no count
  is checked by `check` alone), read when the watch starts. Host
  shutdown ends a watch as `failed`. Every load, and a failed load in
  `recover`, stops a desktop watch of a session the host holds no watch
  for; an `unwatch` the desktop refuses is asked again at each watchdog
  tick. Watch mode and `screen_read {ago}` use only the host's own
  watch: the host gives the computer kit a `RecallGate`
  (`ComputerKit::gate_recall`); a kit with none leaves it to the
  desktop. A held glance never used goes at the first watchdog tick past
  120 s. Glances are one at a time per session for the host's own
  calls; the computer kit's tools call the desktop on their own.
- Extra public items: `SCREEN_WATCH_MAX_MS`, `Indicators::new`,
  `screen::picture`, `Win.selection`, four `Fault` variants, the fake's
  knobs and readers and `samples`, `WatchBench::ring_len`,
  `watch::contract::complete`, `Recorder::context_screen` (takes the
  screen fields as a `RequestContext`), `watch::{RecallGate, no_watch}`,
  `ComputerKit::gate_recall`, `Grants::revoked`,
  `ScriptedDesktop::fail_unwatch`. New codes:
  `computer.no_glance`, `computer.exclusions_full`, `senses.timeout`.
- The preset loader names `senses.stealth` when it is given; the loop's
  watch tests are in `tests/screen.rs`.
- Added tests: T-LIV-03-5, T-LIV-05-4, T-LIV-09-4, T-LIV-11-5,
  T-LIV-14-4, T-LIV-15-5, T-LIV-15-6.
- Left out: T-LIV-04-4 (the memory host takes only the scripted model,
  so no gateway can stand in front of it), T-LIV-22-2 and T-LIV-22-3 (no
  transcript tail in the context yet; `senses-call-screen` is not
  written), and the V2 rows.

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

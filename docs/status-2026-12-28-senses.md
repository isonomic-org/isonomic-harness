# Status: 28 December, senses

Moved from `status.md`, newest first.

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

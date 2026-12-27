# Status

Newest first. Every deviation from the Milestone 0 plan is stated here.
Entries for the Milestone 0 crates (step 0 through harness-host) are in
`status-milestone-0.md`; later entries are in `status-2026-11-15.md` (15
November and before), `status-2026-11-16.md`, `status-2026-11-28.md`
(27 to 29 November), `status-2026-12-06.md`, `status-2026-12-07.md`,
`status-2026-12-08.md`, `status-2026-12-09.md` (the earlier entries of
9 December), `status-2026-12-09-late.md` (the later ones) and
`status-2026-12-13.md` (the memory and component entries of 13 December).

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
3. **Shell kit, what is left** (#52): `send_input` is not built. The
   engine's backend runs `shell::contract` and brings the tests that
   need real processes; a preset that names `shell` in `[kits]` is the
   app's.
4. **Web and browser kits, follow-ups** (#53 shipped the kits; see its
   entry in `status-2026-12-06.md`): no built-in preset names `web` or
   `browser` yet.
   **Spec size, over the limit**: the kit and skill specs are 6362
   bytes for 20 tools, 1754 over the 4.5 KiB allowed. The check in
   harness-core `tests/specs.rs` holds them at 6362 so none grows; the
   specs need shortening (which changes the fixtures' bytes).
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

## 2026-12-27 — A model that says nothing ends the turn sooner (#181)

A request that timed out (`model.timeout`: the model server's own, or
the hang watch's after `policy.hang_ms` of silence) is tried again only
once in a step, where other transient errors are tried twice. With the
built-in presets a silent model now ends the turn after about ten
minutes instead of fifteen, failed with `model.timeout`, which stays
transient so an app offers Retry. The engine's own gateway may retry
inside one request; that is the engine's. No schema or API change.

## 2026-12-23 — Captures: the loop and the host

A person can start, stop and throw away a capture, and a dictation is
typed where they are (`docs/captures.md`): `harness_loop::capture` holds
the states, `harness_host::captures` the calls and the listener's task,
`harness_policy::capture::judge` who may start one. New preset
`dictation`. Everything runs on the fakes; no engine implements the
traits yet.

Not here yet: clean-up by a model, a meeting's notes and its end after
long silence, watching the screen, and the microphone's echo.

Follow-up, older than this and true of every call that writes: a caller
that drops the call while the store appends loses that batch, and the
session's next write is refused. The flush needs a task of its own.

## 2026-12-23 — Captures: the events [nm]

Schema revision 3: `capture.start`, `transcript`, `capture.end`,
`capture.delivered`, and the scope kinds `audio` and `typing`
(`docs/captures.md`). All additive; every fixture that existed keeps its
bytes. The new fixture `dictation` holds them.

## 2026-12-23 — Senses: listening and typing, as traits

`harness-senses` defines `Listener` and `TextSink` with their fakes and
contract suites (`docs/senses.md`), and `harness-core` the codes
(`senses::errors`) and `capture::InsertMethod`. No schema change; nothing
calls them yet. An engine can implement both now and run the suites.

- `Focus` carries the app's writing style, so the engine keeps the list of
  apps that run commands.

## 2026-12-23 — Dictation: the text rules

`harness-senses` has its first code, two modules of pure functions. The
rules are in the new `docs/dictation.md`. No schema change.

- `transcript`: `Assembler::take` turns what a recogniser returned into
  numbered segments. It drops empty text, stock phrases and repeats, and
  writes the person's own words as they write them.
- `dictate`: `join` and `polish` turn a dictation's segments into the
  text to type, in three styles. `deliverable` is the last check on any
  text that is typed.

## 2026-12-23 — Runtime: steps cost the same on long threads, and the model recovers from full context, cut replies and repeats [nm]

The rules are in the new `docs/runtime.md`. The schema is at revision 2;
every fixture that existed keeps its bytes, header included.

- **Requests** come from a view kept in step with the log, equal to the
  log walk on every step. They keep the prefix of the request before, and
  a report says when they do not.
- **Compaction** plans on an estimate anchored on the server's own count,
  at 85 percent of the window, down to a low-water mark, with summaries
  on the conversation's prefix, a guard against useless ones, and a call
  to ask for one.
- **Recovery**: retries that wait, overflow, cut and empty replies,
  repeated calls and text, a wrap-up reply, a queue of 16, sealed results
  that say what is known.
- **Tests**: four fixtures (`summary-prefix`, `retry-overflow`, `wrap-up`,
  `compact-request`), the model client contract, and
  `cargo xtask report` rows. In a sandbox, release build:
  `step_overhead: 0.170 ms at 50 turns, 0.420 ms at 400 turns, ratio 2.5
  (<= 12)`. Of 1,784 replies in the fixtures 7 changed their prefix: 6
  after a compaction, 1 on a continue; none unknown.
- **Request digests** changed for chat-basic and long-thread (a title
  request holds less of the conversation) and autonomous-run (the summary
  request).

Choices where the design left room:

- Equal calls with equal results in one step count once toward a repeat.
- Drawn lines (rules, separators) do not count as repeated text.
- `NothingToCompact` is also the answer when a plan exists but would not
  make the request smaller.
- A session's log does not carry its preset's text yet, so a session still
  needs its preset kept to load.

**API changes other repositories must follow**

- `HostError` is `#[non_exhaustive]`, with `Busy` and `NothingToCompact`;
  `send` answers `Busy` for a 17th waiting message.
- `ModelCaps.tokens_per_kchar` and `ModelRequest.hints` are new fields;
  `ModelEvent::Usage` and `Update::Context` new variants.
- `ErrorInfo.retry_after_ms` and `Summary.carry` are new fields.
- The compaction budget is at most 85 percent of the window.
- A summary request is the conversation with the instruction as its last
  user message; its system text is the session's own.
- Retries wait: the host sleeps through `Spawner::sleep`.
- The full context's code is `context.overflow` (was
  `model.context_overflow` in the scripted model).
- For users of `harness-loop`: `Input::Compact`, `Refusal::Busy` and
  `NothingToCompact`, `Output::Wake` and `Output::Report`.
- `JSON_SCHEMA` is the root of a schema in six files; bundle it with
  `SCHEMA_PARTS`.

## 2026-12-14 — Tests: fixtures re-run from their own logs, model faults by name, request checks on every model request

How tests are written is in `docs/testing.md`. No schema change: the
schema revision stays 1 and no fixture's bytes changed except the new one.

- **Scripted model.** Lanes (`reply`, `title`, `summary`, and lanes a
  test adds), a strict mode, a record of every request, and the request
  check on each (`check_request`, `TAG_RULES`; `unchecked` and
  `allow_empty_system` to leave it, or its empty-system rule, out).
- **Faults.** `ModelFault` by name, a seeded `mix`, a 500-step soak under
  it. `harness_core::fault::FaultPlan` with `FaultyStore`, `FaultyFiles`,
  `FaultyExec` and `FaultyEgress`; the host's store fault tests and a
  crash and restart test use them.
- **Suites.** Every contract suite has `CASES` and `tally`, counts its
  cases, names the case that fails and waits a bounded time
  (`harness_core::contract`). New suites: the session store
  (`harness_log::store::contract`, eight cases, two canaries) and, split
  out of their modules, the grants and user-action suites.
- **Fixtures.** A change ledger (`CHANGES.json`), a request digest per
  fixture (`REQUESTS.json`, `cargo xtask replay --write`), re-runs from a
  fixture's own log through the real loop and host (`cargo xtask replay
  --rerun`, `RERUN.json`), and the `faults-model` fixture.
- **Checks.** Snapshots of the spec sizes, of every error code and of the
  context after a compaction. `cargo xtask deps` also refuses the network
  and process modules in library tests and the system clock in library
  source; test data names no machine path.

Deviations that matter to readers:

- Outside strict mode a request whose lane is empty takes the next reply
  of the reply lane, so tests written before lanes keep working. Strict
  mode is the rule for new tests.
- A re-run needs the preset the session ran on, and the log names it only
  by id and version. Only sessions on a built-in preset at the version the
  harness ships re-run; the older fixtures, and the autonomous and
  app-preset ones, are listed with their reasons in `RERUN.json`.
- The ledger field is `release`, the harness version a change was made in.
- `harness_core::all_codes()` lists the codes harness-core defines (kits,
  shell, components). The `model.*` codes are strings the scripted model
  and the `faults-model` fixture use; harness-core has no constants for
  them.
- The shell suite's `Bench::wait` defaults to a bounded poll of
  `harness_core::contract::wait`; it is no longer an unbounded loop.

API changes other repositories must follow:

1. **Suites count their cases.** Each suite gained `tally` and `CASES`,
   and `run` checks the tally. Call `tally` and then
   `harness_core::contract::check_tally(&t, CASES, &absent)`, with the
   capabilities the backend lacks as `absent`.
2. **Bounded wait.** A suite fails a future that does not finish in
   10 seconds (`WAIT_MAX`); the wait sleeps until the future is woken. A real backend whose futures take wall time overrides
   `Bench::wait` (shell suite).
3. **Fault tests.** Use `harness_core::fault::FaultPlan` and the wrappers
   (`harness_log::faults::FaultyStore`, `harness_toolkit::faults::*`)
   in place of local ones.
4. **Session store.** An engine store must pass
   `harness_log::store::contract` (`tally` and `CASES`).
5. **Model failures.** Report them through `ModelClient` as
   `model.unreachable`, `model.stream_closed`, `model.rate_limited`,
   `model.server_error` and `model.context_overflow`; the first four are
   transient, the last is not, as `ModelFault` builds them.

## 2026-12-13 — Typed confirmation and batch approvals [nm]; streaming calls; the widget tier; tokens on answers and actions

All in `docs/components.md`. Schema changes [nm], each optional and
absent unless used, so every existing log and fixture is unchanged
byte for byte: `confirm` and `calls` on `approval.request`, `batch` on
`session.start.components` (whose `show` and `ask` now take up to 16
names). The live delta gains `call`, `tool` and the `tool_output` kind.

- **Gates.** `confirm: typed` when a call cannot be undone and no grant
  allows it without asking. For an app that sets `batch`, calls right
  after an asked call to the same tool with no scope, that policy asks
  about under the same rule, are asked once (`calls`), decided with one
  token, run one by one and judged again before each runs.
- **Streaming.** `ModelEvent::ToolInput` fragments: the call's id is
  minted at the first one; show and ask calls stream as `tool_input`
  deltas naming the call and tool. `Host::tool_output` and
  `Input::ToolProgress` stream a running call's output. A resumed
  session mints ids after the highest recorded.
- **Widget tier.** `tier` and `actions` on `DisplaySpec` and `AskSpec`;
  `show_cards`, `show_recommendation` and `ask_review` in the tier;
  `[display] found`, `[ask] found` and `find_widget`, one widget at a
  time for the rest of the turn, each within 2048 bytes;
  `max_per_turn` for both, which may only tighten 3 and 2.
- **Tokens.** An ask answer with values needs a token on
  `client_tool_result` (new fifth argument); a component action (a
  `json` block on `send`, `Input.user_action`) needs one, is checked
  against the shown call and the spec's actions, and freezes the
  component. `ScopeResolver::verify_action` (provided; refuses the new
  kinds by default), `Target::Result` and `Target::Action`, and the
  contract over four kinds.

Deviations: kit calls and memory changes are never batched (each kit
call resolves against the files as they are when it runs; each memory
change is checked against the memory written before it). No built-in preset names a widget of the tier,
and the chat preset is unchanged. Live output comes through
`Host::tool_output`; the shell kit does not call it yet. An id named
only on the live channel, for an attempt that failed, may be given again
after a restart (recording it would change the schema again).

For other repositories (each [nm] on the wire): isonomic-sdk carries
`confirm` and `calls` on approvals, `batch` in `components`, `call`,
`tool` and `tool_output` on deltas, the token on `tools.result` and on
`sessions.send`, and the new `ModelEvent::ToolInput` where the engine
streams a model; the engine's resolver implements `verify_action` and
runs the contract. The conversation kit draws the typed confirm dialog,
the confirmation card for a batch, partial input from deltas,
`show_cards`, `show_recommendation` and `ask_review`, and sends the
tokens.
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

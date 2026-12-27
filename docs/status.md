# Status

Newest first. Every deviation from the Milestone 0 plan is stated here.
Entries for the Milestone 0 crates (step 0 through harness-host) are in
`status-milestone-0.md`; later entries are in `status-2026-11-15.md` (15
November and before), `status-2026-11-16.md`, `status-2026-11-28.md`
(27 to 29 November), `status-2026-12-06.md`, `status-2026-12-07.md`,
`status-2026-12-08.md`, `status-2026-12-09.md` (the earlier entries of
9 December), `status-2026-12-09-late.md` (the later ones),
`status-2026-12-13.md` (the memory and component entries of 13 December)
and `status-2026-12-14.md` (14 December and the later entries of 13
December).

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

## 2026-12-27 — Tools: more tools in less prompt, input repaired, long results kept, connected apps

The tools package (`docs/tools.md`). The offer fits specs in bytes per
profile and names what is left out in one line; `find_tool` searches
and runs those. A call's name, input text and types are repaired where
that is unambiguous and noted in `tool.result.meta`; a fifth identical
call is refused; three steps of refused calls end the turn. Calls of a
step run a few at a time; each has its own deadline. Long results are
cut in the middle with `[cut: N bytes left out]` (the old marker of
recorded fixtures is kept), share a step budget, and are kept for
`result_read`. The connectors kit lists and calls connected apps, and
the connector gate asks first for a connector nobody reviewed
(`harness_loop::Link::Ask`). No schema revision. New refusals of client
registrations (names, 800-byte specs). The switch
`policy.undeclared_client_effects` is a rule change, off. The `Deps`
fields `files`, `skills`, `web`, `exec` stay deprecated for one release.

Deviations: a re-offer reaches the loop as a new `Input::Offer`;
`Config::new` runs every call of a step at once unless the host sets a
width; `ConnectorsKit::new` takes the service only (the host keeps cut
results); the host's asker and `Input::Ask` are not built, so every
connector question is declined; two equal calls in one step count once
for the repeat rule. Open: T-TLS-02-4 (the two-host run of kits-offer),
T-TLS-25-3, and the not-logged answer test, with the asker.

## 2026-12-27 — A waiting question survives a restart (#182)

A session whose open turn waits only on an `ask_user` question is no
longer sealed when it loads after a restart: the question still waits,
`open_session` lists it, and its answer goes on with the turn
(`harness_loop::seal::question`, `Session::open_questions`). The turn
must have every other call of its step answered and no approval open;
otherwise it is sealed as before. The rebuilt turn takes from the log
its steps as the step limit counts them, its usage and meter, whether
it made a summary, and its record of repeated calls. This is the
restart rule of AGT-15 ahead of the agents package. No schema or API
change other than the new `Session::open_questions`.
## 2026-12-27 — A model that says nothing ends the turn sooner (#181)

A request that timed out (`model.timeout`: the model server's own, or
the hang watch's after `policy.hang_ms` of silence) is tried again only
once in a step, where other transient errors are tried twice. With the
built-in presets a silent model now ends the turn after about ten
minutes instead of fifteen (a server that times out itself after two
minutes: about four), failed with `model.timeout`, which stays
transient so an app offers Retry. Open: ending within five minutes
when the hang watch fires needs either no retry after it or a shorter
`hang_ms` for remote models; both are the owner's call. The engine's own gateway may retry
inside one request; that is the engine's. No schema or API change.

## 2026-12-27 — Following a session mid-reply starts with its beginning (#178)

A subscription that starts while a reply is being written first gets
what the open step has written so far, one delta per block or running
call, then the live pieces (`harness_host::events::open`). The durable
event that replaces a text (the step's `assistant` or `attempt`, its
`step.end`, the call's result, the turn's end) drops it, and so does a
fault of the session. A running call keeps only the last 16 KiB of its
output for this. Nothing is stored; no schema or API change.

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

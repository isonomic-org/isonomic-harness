# Status

Newest first. Every deviation from the Milestone 0 plan is stated here.
Entries for the Milestone 0 crates (step 0 through harness-host) are in
`status-milestone-0.md`; later entries are in `status-2026-11-15.md` (15
November and before), `status-2026-11-16.md`, `status-2026-11-28.md`
(27 to 29 November), `status-2026-12-06.md` (6 December, but its purge
entry, kept here for its API list) and `status-2026-12-08.md`.

## What is left, in priority order

"Design" is "Tool kits: architecture v0.3", which is not in this
repository. "Review" is `docs/architecture.md` on the branch
`docs/architecture-review` (not merged). [nm] marks a change to the
session event schema or the SDK wire.

1. **State that survives a restart**. Open choice: a preset snapshot in
   the log [nm], or a `PresetStore` trait so a session never falls back
   to `chat`. Then the limits and the catalog text in `session.start`
   [nm]; `get_meta` and a paged `list_meta`. The meters are already
   rebuilt from the log.
2. **Shell kit, what is left** (#52): `send_input` is not built. The
   engine's backend runs `shell::contract` and brings the tests that
   need real processes; a preset that names `shell` in `[kits]` is the
   app's.
3. **Web and browser kits, follow-ups** (#53 shipped the kits; see its
   entry in `status-2026-12-06.md`): no built-in preset names `web` or
   `browser` yet.
   **Spec size, over the limit**: with `skill_save`, the six web and
   page tools and the three shell tools together the kit and skill
   specs are 6003 bytes for 19 tools, 1395 over the 4.5 KiB allowed.
   The check in harness-core `tests/specs.rs` holds them at 6003 so
   none grows; the specs need shortening (which changes the fixtures'
   bytes).
4. **The component catalog in the system text** (#69) [nm]: open question
   in the issue on how the text reaches the harness.
5. **Cost per step**: planning without cloning the log
   (P2), incremental indexes and history (P1), a better token estimate
   (C1), a stable prefix (C2).
6. **Faults and untrusted content, still open**: a user-action token
   bound to the input and used once [nm]; a user-action token for a
   question's answer [nm]; the turn inbox closes turns by recursion as
   calls did; A
   personal skill's name, in the catalog section or in a refusal that
   lists the offered skills, does not set the untrusted flag; loading it
   does.
7. **Files kit follow-ups** (#63 to #66): the rest of a search, an edit
   racing a write, undo out of order.
8. **Agents as principals with their own grants** (`docs/requests.md`,
   from isonomic-id): open, not started.
9. **Coupling** (review phase 4): a specs crate out of harness-core [nm],
   one `Kit` trait, a `MemoryHost` builder.
10. **Memory** (#15 to #20): out of version 1.
11. Milestone 0 gate items still open in `PROGRESS.md`: the schema freeze
    (9), and the report and smoke runs on the Intel Mac (12, 13).

## 2026-12-09 — An engine tool that never returns is given up

An engine tool call now runs against its own cancel token (harness-host
`calls.rs`, moved out of `host.rs`): when the call is cancelled (the
person cancels, the turn is cancelled, a budget stops it, the session
fails or the engine shuts down) its task stops where it waits, even on
a tool that never returns, and its handle goes. The result is recorded
as cancelled, as before. A purge still stops the work as it did.

Time limit: no new preset field. The preset's `policy.hang_ms`, which
already gives up a silent model request, now also gives up engine calls
still running when it passes: each is stopped and answered with a
`tool.timeout` error the model reads, and the session stays open
(before, the session failed with `loop.hang`). A shell kit call is not
dropped: it is asked to stop, and its own stop ends the command, or the
process it became, before the call ends. Tests: `calls_tests` in
harness-host (cancel, shutdown, timeout, each followed by a turn that
runs) and a shell command waited on past the hang time in
`tests/shell_kit.rs`.

## 2026-12-08 — Revoking a grant clears the approvals based on it

`MemoryGrants::revoke` also drops every session approval of the app on a
scope the revoked grant covered, so issuing the grant again asks again.
New suite `grants::revoking` for an implementation that can issue and
revoke.

## 2026-12-08 — A saved skill never shadows another app's skill

`SkillStore::taken` and `propose` count every kept skill of the name:
any root, any state and any app's own skills, not only the saving app's.
A personal skill wins over the others in every app, so `skill_save`
refuses such a name with `skills.exists` before the person is asked. A
store outside this repository follows the changed contract
(`store::contract`). Tests: `store::contract`, `tests/save.rs`.

## 2026-12-08 — A command is shown as it runs

`run_command` refuses, before any approval, a command or path holding a character
that is not shown or that changes how it is shown: terminal controls
other than newline and tab, text-direction marks and invisible format
characters (`shell::hidden`; `tool.input`). Tests: `shell::hidden`,
`tests/shell.rs`.

## 2026-12-08 — A client call its app never answers (#75)

A client call other than an ask must be answered within the preset's
`client_timeout_ms` of being sent, whether or not the app is connected.
Past it the call ends as a `timeout` with code `client.timeout`, and the
model goes on; a result that comes later is dropped as before. Asks keep
no limit while their app is connected. `ClientCalls::start`
(harness-tools) takes the time to answer by.

### API change other repositories must follow

**`client.timeout`** is a new tool-result error code: the app was
connected but did not answer. An app may tell it apart from
`client.gone`.

## 2026-12-08 — Titles and empty messages (#80)

`rename_session` and `CreateOptions.title` refuse a title over 200 bytes
or with a control character. `send` refuses input with no text,
attachment or mention, before a turn opens. Titles the harness makes
itself, the model's and the heuristic one, are tidied the same way
(`Title::tidy`: control characters as spaces, cut on a character to 200
bytes).

### API change other repositories must follow

**`HostError::InvalidInput(reason)` is a new variant.** A match on
`HostError` with no catch-all arm needs one more arm; the SDK's agents
map should give it its own error code, with the reason as the message.

## 2026-12-09 — Input too long for the log; probes for every event type; doc notes

- **harness-log**: `check_event` refuses an event whose JSON line would
  be longer than `LINE_MAX` (16 MiB), the longest `decode` reads back
  (`LogError::EventTooLong`, naming the seq and type); `json_len`.
  `encode` still writes what it is given. API change other repositories
  must follow: `LogError` has a new variant.
- **harness-host**: every event is checked before it is appended. One
  that fails is not written and the session faults as for a refused
  append (`store.append`, the reason in the `session.fault` record),
  so its log stays readable. Before that, `send` refuses content,
  `answer_question` and `decide_approval` a worded answer, and
  `client_tool_result` an error of more than `MESSAGE_MAX` (8 MiB, half
  of `LINE_MAX`) as JSON with `InvalidInput`, and the session goes on.
  Choice: refuse, not cut: a cut message is not what the person sent.
  What can still reach the backstop: a model reply, or client tool specs
  (a request that large ends the turn as `context.too_large` first).
- **harness-log** `probe`: the per-type list is one function, tested
  against `EVENT_TYPES` and against every fixture event.
- **Docs**: `docs/host-api.md` and the guard: client tool schemas are
  checked as written (`nullable` is not understood; `null` for an
  optional field is refused unless the schema allows it); a question in
  a session a third-party app owns is answered by the shell only.
- No schema or wire change; fixtures untouched. Tests: harness-log
  `tests/decode.rs`, `src/probe.rs`; harness-host
  `tests/long_input.rs`; harness-tools `tests/guard.rs`.

## 2026-12-09 — A missing fork point is an error; results without a step stay in order

A fork whose `at_seq` is not in its parent's log used to take the whole
parent as its history. Now `resolve_fork` (harness-log) returns
`HistoryError::NoForkPoint`, and the host does not load such a fork:
recovery records `session.recover_failed` for it and loads the rest,
and a call that loads it (a send, a fork) gets
`HostError::Store(Backend)` with the reason, which names the session
and the seq; here it means the stored history is damaged, so trying
again does not help. API change for other code: `resolve_fork`
returns a `Result`, and `HistoryError` has a second variant.

A `tool.result` without a step id used to be placed after the whole
history. It now goes with its call's step while that step is open (one
message, in call order), and otherwise where it stands in the log, before
the next message. No fixture has such a result: every request digest of
`cargo xtask replay` is unchanged, and the event schema is unchanged.
Tests: `tests/fork_and_results.rs` in harness-log and
`tests/fork_point.rs` in harness-host.

## 2026-12-09 — Pre-approved outward tools and the host ceiling, through the host

An app's `policy.allow_outward` was already held to the host's ceiling
in `Preset::check_ceiling` (refused, as a looser limit or autonomy is:
not clamped), which passes it only under a ceiling of `trusted`. Now
tested through `put_preset` too: below `trusted` the preset is refused
with a `policy.allow_outward` diagnostic, listed with it, and opens no
session; under `trusted` it opens one. The built-in presets validate and
pre-approve nothing. No code change. Tests:
harness-host `tests/preset_ceiling.rs`.

## 2026-12-09 — "Allow for this session" covers the same tool only

A person's answer for the session covers the same tool acting the same
way on the same folder or site, in that session: another tool on that
place, or the tool on another place, asks again. The grants keep the
answer for the act and the place as before (so revoking the grant ends
it); the host keeps which tool it was for (`allows`). An answer for
always is a standing grant, as before. API change other repositories
must follow: the host now reads the standing grants alone with
`Grants::check` on the empty session id, which no session has. Tests:
`tests/session_allow.rs`.

## 2026-12-09 — The input guard checks nested fields

A tool call's input is now checked below the top level too: `type` (a
name or a list of names), `required` and `properties` of nested objects,
the `items` schema of arrays, and `enum` at any level (numbers compare
by value). A reason names the path, such as `options.mode` or
`edits[2].path`. The walk stops descending after `DEPTH_MAX` (16)
levels and after `NODES_MAX` (10,000) checked values, leaving the rest
to the tool, so a huge input costs bounded work and nothing accepted
before is refused unless its schema forbids it. Top-level reasons are
unchanged. Tests: `guard` in harness-tools.

## 2026-12-09 — A cancelled model stream ends at once; task handles go

A model request's task (`harness-host` `stream.rs`, moved out of
`host.rs`) waits on its stream's next item and on its cancel token
together: a cancel (the person's, a stop, or the watchdog giving up on
a silent request) ends the task even when the stream never yields
again. `CancelToken::cancelled` is the future for that. The host keeps
a task's handle only until the task is over: finished handles go
whenever a new task starts (one that panicked stays until the watchdog
reports it), so they no longer pile up between watchdog passes. For
tests, `ScriptedModel::hang` queues a reply whose stream then never
yields. Tests: `stream_tests` in harness-host.

## 2026-12-09 — Log decode names the line and field

`harness_log::decode` still reads a generation whole or not at all, but a
failing line now says where: `LogError::Field { line, field, error }`
names the field at fault (the envelope's, the `type`, or the payload's,
with the real reason instead of "malformed event"), and
`LogError::LineTooLong` refuses a line over `LINE_MAX` (16 MiB, far
above a 64 KiB tool result or a `step.start` with every tool spec)
before it is parsed. Both variants are additions. The version 0
migration makes up no values: a row without `ts`, a non-empty `kind`,
or the `text` (and a reply's `stop`) v1 needs is refused with a `Field`
error naming it (`migrate::step_checked`; `step` keeps its signature).
Tests: `decode` in harness-log.

## 2026-12-09 — Only a caller that may decide answers a question

`answer_question` now takes the callers `decide_approval` takes: the
shell, or the owning app unless it is a View or third-party code, which
get `NotAllowedToDecide` and nothing is written (harness-policy
`may_answer`, also the caller check of `may_decide`). No user-action
token is asked for: the call has none to give, and a token names one
approval; adding one changes the SDK call. Tests: `who_may_decide` in
harness-policy, `only_a_caller_that_may_decide_answers_a_question` in
harness-host `ask`.

## 2026-12-09 — Calls that end at once do not grow the stack

Checked: the calls of a step already run from one loop (`drive` in
`harness-loop` `tools.rs`): a call that ends as it is dispatched (no
such tool, bad input, denied, refused past the step's limit) records its
result and returns there, and the next batch starts from the loop, not
from inside the one before. A test now holds it: 5,000 serial calls that
all end at once, with the limit at `MAX_STEP_CALLS`, run on a 512 KiB
stack (`tests/many_calls.rs`); with the next batch started from inside
`finish` it overflows. No change to the code or the fixtures.

## 2026-12-09 — A title step's reply is cleaned

The title is taken from the title step's reply only after its turn
header, special tokens, thinking blocks (with or without attributes), a
`Title:` label or a lead-in before one ("Here's a title:"), heading, list
and quote marks with the space after them, and quotes or emphasis that
wrap the whole line are left out. The first line with a letter or digit
is kept, unless it only leads into the next (`harness-loop`
`title::from_reply`). A reply with nothing left, or a
thinking block that never closes, gives the heuristic title. Tests:
`title` in harness-loop.

## 2026-12-09 — An app that goes as soon as it reads a client call (#122)

Tests only: `tests/client_drop.rs` disconnects the app from inside the
append that logs a client call, with the host told before or after the
channel shows it, for one call and for a later serial call, and after
the call reached the app. In every order the log, a subscriber that
comes back (from the start or from the call) and the snapshot show the
session awaiting the app with the call named; it is active again when
the app comes back, and awaits it again when it goes again. No change
to the host was needed.

## 2026-12-09 — A session's row before its events reach a subscriber

The host writes a session's row (title, status, meters) before it hands
the events that changed it to live subscribers, so a list read as soon
as an event arrives already shows it; a `title` event no longer comes
before the title is in `list_sessions`. (A subscriber catching up from
the store can still read an event while its row is being written.) A session purged while its row is
written publishes nothing. Tests: `tests/row_first.rs`.

## 2026-12-09 — A client result that comes before its call is dispatched (#118)

An app that answers a client call as soon as it reads `tool.call` from
the log, before the host has dispatched the call (in the same flush, or
after an approval, a scope check or the serial calls before it), is no
longer dropped as late (`tool.result.late`) with its turn left waiting.
The result is held, at most 64 a session (`early::HELD_MAX`), and given
to the loop when the call is dispatched; the call is then not sent to
the app. A result for a call the log does not show open is still late.
Tests: `tests/client_race.rs`.

## 2026-12-09 — Files: undos out of order (#66)

`FileSystem::undo` refuses, changing nothing, an undo whose places a later
change still holds (`files.changed_since`), a purged session's included,
so undos out of order never lose a file; a folder a change made goes with
the last change in it. A name search under a link to the folder's root
names hits through the link. The matcher's speed tests count steps.
API change other repositories must follow: the engine's file service
keeps the new undo rule (`files::contract`).

## 2026-12-09 — Files: the smallest cases by hand (#65)

The files invariants keep their seeded generator, with no new dependency
(deviation 14, now decided). Since it does not shrink, the smallest cases
a shrinker would reach are kept by hand in `tests/files_caps.rs`, run
through the same checks: edges of the empty file, the 512-byte display
line, line endings, the smallest caps, a listing of exactly a page and
one past it, clipped names, and linked folders listed out of order.

## 2026-12-06 — Purge: running tools, a purged session's faults; API changes for other repositories

No change to the event schema or the preset format.

- **harness-host**, new module `running`: a purge stops the engine
  tools its sessions have running (a run, and a kit call's resolve) and
  waits until they have stopped before it deletes anything. Before, a
  files-kit write that ended after the purge left a pre-image or a blob
  for a session no later purge lists. Stopped work is dropped where it
  waits and its result reaches nobody; a tool that blocks its thread
  holds the purge until it returns.
- **harness-host**: a purged session is never treated as failed. When
  the store cannot delete an append that landed after the purge, the
  session gets no `session.fault` record and no loop rebuilt from the
  deleted log; the host remembers the log that is left (it has no row)
  and the app's next purge deletes it. Remembered in memory only: a
  restart before that purge leaves the log, which no row names.
- **harness-host**: a fork made as a purge of its app ends is not kept
  (`NotFound`), as a load is not. A session a purge refuses, fork or
  load, leaves no skills state: already so, now under test.
- **harness-host**: a purge that is dropped before it ends (its caller
  gave up while it waited for a tool or a store) leaves no session
  held. Before, the sessions it had marked as purged stayed in the
  host, dead, until the next purge. Now they are let go of as after a
  failed store: subscribers end, the tools stay stopped, what the
  stores kept loads again and the next purge finds it.
- **harness-host**: a second purge of an app while one runs waits for
  it to end and then purges what is left; its answer is its own.
  Before it answered zeros at once, also when the first then failed.
- **harness-tools**: a result over the output limit keeps the order the
  tool gave it: text stands where it stood between the blocks that
  stay. Before, all text moved in front of the kept blocks.
- **Docs**: `host-api.md` was 13 bytes under the file size limit; its
  "As built" list is now `host-api-as-built.md`.
- Tests: harness-host `src/running.rs`, `tests/purge_tools.rs`,
  `tests/purge_races.rs`, `src/inner_tests.rs`; harness-tools
  `tests/tools.rs`.

### API changes other repositories must follow

Four changes of this date touch code outside this repository when it
moves to this revision. Each stays open here until that code follows.

1. **`FileSystem::forget(sessions)` is a required method**
   (harness-toolkit). For every `FileSystem` implementation, the
   engine's first: drop what was kept to undo the named sessions'
   changes, and leave the files as they are. `files::contract` checks
   it.
2. **`harness_loop::Input::Model { step, event }` and
   `Input::ModelError { step, error }`** name the step whose request
   they answer. For code that feeds a loop without harness-host: pass
   the `step` of the `Output::Request` being answered; an input for
   another step is dropped.
3. **`purge(caller, app)` is shell only**; an app gets `Unauthorized`,
   also for its own name. For isonomic-sdk: `sessions.purge` with `{}`
   from an app no longer purges the app's own sessions, so the `agents`
   interface text, `proto::auth`, the testkit's host mapping and the
   conformance cases for an app's own purge need the new answer. This
   changes what the SDK's `agents` interface promises its callers.
4. **Engine tools must be safe to drop at any await**, since a purge
   drops a running one. For the engine's tools and `FileSystem`: a
   write is complete or absent at every await.

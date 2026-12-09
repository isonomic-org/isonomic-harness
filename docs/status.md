# Status

Newest first. Every deviation from the Milestone 0 plan is stated here.
Entries for the Milestone 0 crates (step 0 through harness-host) are in
`status-milestone-0.md`; later entries are in `status-2026-11-15.md` (15
November and before), `status-2026-11-16.md`, `status-2026-11-28.md`
(27 to 29 November), `status-2026-12-06.md` (6 December, but its purge
entry, kept here for its API list), `status-2026-12-08.md` and
`status-2026-12-09.md` (the earlier entries of 9 December).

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
   specs are 6297 bytes for 20 tools, 1689 over the 4.5 KiB allowed.
   The check in harness-core `tests/specs.rs` holds them at 6297 so
   none grows; the specs need shortening (which changes the fixtures'
   bytes).
4. **The component catalog in the system text** (#69) [nm]: open question
   in the issue on how the text reaches the harness.
5. **Cost per step**: planning without cloning the log
   (P2), incremental indexes and history (P1), a better token estimate
   (C1), a stable prefix (C2).
6. **Faults and untrusted content, still open**: a user-action token
   bound to the input and used once [nm]; a user-action token for a
   question's answer [nm]. A personal skill's name, in the catalog
   section or in a refusal that lists the offered skills, does not set
   the untrusted flag; loading it does.
7. **Files kit follow-ups** (#63 to #66): the rest of a search, an edit
   racing a write, undo out of order.
8. **Agents as principals with their own grants** (`docs/requests.md`,
   from isonomic-id): open, not started.
9. **Coupling** (review phase 4): a specs crate out of harness-core [nm],
   one `Kit` trait, a `MemoryHost` builder.
10. **Memory** (#15 to #20): out of version 1.
11. Milestone 0 gate items still open in `PROGRESS.md`: the schema freeze
    (9), and the report and smoke runs on the Intel Mac (12, 13).

## 2026-12-09 — Undo a change from the chat

`undo_change` (files kit, last of the changes) undoes a change this
session made: the latest at, under or above `path`, or the latest of all when
`path` is empty. Access picks the change from `FileSystem::changes` and
the call undoes exactly that one. It always asks, once, as a change that
cannot be undone; a change that cannot be undone now is refused at
access without asking (`docs/kits.md`). `MemoryFs` honours `keep`: a
change told to keep nothing keeps its places only. The kit and skill
specs grow from 6003 to 6297 bytes; the files fixtures change with
them. Tests: harness-toolkit `tests/files_undo.rs`, harness-host
`tests/files_undo.rs`, and the contract's listing row.

### API changes other repositories must follow

- `FileSystem::changes(app, session, max)` (provided; by default it lists
  none, and the chat can undo nothing): this session's changes that are
  not undone, newest first, at most `max`, each `Undoable`,
  `Blocked(path)`, `NotKept` or `Conflict(path)` (`files.undo_conflict`,
  #159) as `undo` would then act. The contract's
  new row checks it. `Change`, `ChangeKind`, `ChangeState` are new.
- Honouring `keep` in `write_with`, `rename_with` and `trash_with`: a
  change told to keep nothing is listed `NotKept`, and its `undo` is
  refused with `files.not_undoable`.
- Two new error codes: `files.nothing_to_undo`, `files.not_undoable`.

## 2026-12-09 — No stale wait on the app (#163, #164)

A session shown awaiting the app is active again as soon as no client
call is open for it: answered, cancelled, or timed out while the app is
gone (#163), or sealed with its interrupted turn when it is loaded from
the log after a restart (#164). While some calls are still open, its
status names those and their next deadline. Before, it kept
`awaiting_client` until the app went and came back. The status code is
in harness-loop `client_status.rs`. Tests: harness-host
`tests/client_back.rs`.

## 2026-12-09 — An app coming back writes only where it was awaited (#161)

An app that went and came back (a chat app switching streams, a view
reloading) wrote `session.status { active }` into every loaded session
of the app, also those that had no call open for it and so had written
no `awaiting_client`. Each moved the session's `updated_at` and so its
place in the person's list. Now a session is told the app is back only
when its latest status is `awaiting_client`; the others get no event.
Test: harness-host `tests/client_back.rs`.

## 2026-12-09 — An undo the person confirmed may overwrite

`FileSystem::undo_with(app, by, overwrite)` (additive; by default
`undo`) is for an undo the person confirmed after a
`files.undo_conflict`: with `overwrite` the places are put back over
what was changed outside the engine since. What is there now (an edited
file, a file or folder added since) goes to the Trash, never away; a
removed folder above what comes back is made again; and the service
notes that the undo overwrote, with what it moved
(`MemoryFs::overwritten`). All or nothing: every place, both ends of a
move and every folder above, is checked before anything changes. Every
other refusal stays: `files.changed_since`, the permission checks, and
a folder above a place that is now a file. Contract row in
`contract/conflict.rs`; `MemoryFs` tests in `memory/undo.rs`.

## 2026-12-09 — An undo never replaces a change made another way (#159)

An undo used to put back what a change replaced whatever its places held
by then, so an edit made since by another app, or outside the engine,
was lost. Now it puts it back only while each place it touched holds
exactly what the change left there; otherwise it is refused with the new
code `files.undo_conflict` and changes nothing. A place edited back to
what the change left undoes again. The code is a constant, not a new
type. `MemoryFs` notes what each change left and compares at the undo; a
service of the engine does the same (a content hash or the kept
post-image). Contract row: `contract/conflict.rs` (a write edited
outside, a trashed path made again, a file added where a folder moved).

## 2026-12-09 — Each change is told its own call's answer (#156)

`FileSystem::write_with`, `rename_with` and `trash_with` (additive; by
default `write`, `rename` and `trash`) take `keep`: the answer
`reversible_at` gave that very call at access. A service then knows, at
the change, what the person was told for it, though another call asked
about the same place in between: keep what it replaces, or refuse, when
told it can be undone; keep nothing when told it cannot. The files tools
use them. Tests: `tests/files_reversible_at.rs` (two calls at one place,
the file growing between their asks).

## 2026-12-09 — Whether a change can be undone, place by place (#153)

`FileSystem::reversible_at(place)` (additive, default: the folder's
`reversible`). The files tools ask it for every place a change touches,
so a change the service cannot undo there (a file over the size it
keeps, say) asks as one that cannot be undone and keeps no pre-image,
instead of being refused. Asked once, before the change; the result
says the same. Tests: `tests/files_reversible_at.rs`.

## 2026-12-09 — The files contract's reading rows on their own (#149)

`files::contract::run_reads` runs the rows a service that only reads must
pass (links, links on disk, reads, listing, search, version control),
without any change; the rows that mix both skip their changes there. A
service that changes files runs `run`. Tests:
`tests/files_contract_reads.rs` (a service that refuses every change
passes it, and fails `run`).

## 2026-12-09 — `skill_save` only for an app that may save skills

`ScopeResolver::may_save_skills(app)` (additive, default `true`): when it
answers `false`, a session of that app is not offered `skill_save`,
whatever its preset says. Asked when a session is created or loaded,
and at every call, so a session opened or forked while the app could
save is refused without asking anyone. Tests:
`tests/skill_save_per_app.rs`.
`MemoryScopes::allow_skill_save(app, allowed)` (through `MemoryHost.scopes`)
withholds or allows it per app in tests; every app may by default.

## 2026-12-09 — An attachment's owner without its bytes (#147)

`BlobStore::meta` (owner, session, type, size; additive, its default
reads the blob) is what `send` asks to check an attachment's owner, so
the bytes are not read for it. Tests: `tests/blob_meta.rs`.

## 2026-12-09 — Client tool specs and preset text are held to the input bound

`register_client_tools` refuses a tool list of more than `MESSAGE_MAX`
as JSON, as it is kept, with `InvalidTools`; `put_preset` refuses a
preset whose text or composed prompt is over it with `InvalidPreset` (a
diagnostic at the top or at `prompt`: escapes can make the prompt longer
than the text). Both reach the log: every `step.start` lists the specs,
`system(preset)` holds the prompt. A model reply is now the only input
the append check can meet.
Tests: `tests/long_input.rs`.

## 2026-12-09 — Queued turns that end at once do not grow the stack

The next queued message is claimed in a loop: a turn refused before its
first step used to claim the next one from inside its own end, one
stack frame per message waiting. No event changes order. Tests:
`tests/many_turns.rs` in harness-loop (5,000 queued messages on a small
stack).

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

Four changes of this date, and those listed after them, touch code
outside this repository when it moves to this revision. Each stays
open here until that code follows.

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
5. **`FileSystem::undo` refuses with `files.undo_conflict`** (9
   December). For every `FileSystem` implementation, the engine's first:
   note what each change left at its places (a content hash or the kept
   content), and refuse an undo, changing nothing, while a place holds
   anything else or a folder above one is no longer a folder.
   `files::contract` checks it.
6. **`FileSystem::undo_with(app, by, overwrite)`** (9 December;
   provided, by default `undo`). For a `FileSystem` that refuses with
   `files.undo_conflict`: with `overwrite`, put the places back all the
   same, moving what is there now to the Trash (never a plain delete)
   and making a removed folder above what comes back again, and note
   that the undo overwrote, with what it moved; check every place first
   (both ends of a move, every folder above) and change nothing if one
   fails; keep `files.changed_since`, every permission check, and the
   refusal for a folder above that is now a file. `files::contract`
   checks it.

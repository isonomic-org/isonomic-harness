# Status

Newest first. Every deviation from the Milestone 0 plan is stated here.
Entries for the Milestone 0 crates (step 0 through harness-host) are in
`status-milestone-0.md`; later entries are in `status-2026-11-15.md` (15
November and before), `status-2026-11-16.md`, `status-2026-11-28.md`
(27 to 29 November), `status-2026-12-06.md` (6 December, but its purge
entry, kept here for its API list), `status-2026-12-08.md` and
`status-2026-12-09.md`.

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
   specs are 6362 bytes for 20 tools, 1754 over the 4.5 KiB allowed.
   The check in harness-core `tests/specs.rs` holds them at 6362 so
   none grows; the specs need shortening (which changes the fixtures'
   bytes).
4. **The component catalog in the system text** (#69) [nm]: open question
   in the issue on how the text reaches the harness.
5. **Cost per step**: planning without cloning the log
   (P2), incremental indexes and history (P1), a better token estimate
   (C1), a stable prefix (C2).
6. **Faults and untrusted content, still open**: a personal skill's
   name, in the catalog section or in a refusal that lists the offered
   skills, does not set the untrusted flag; loading it does.
7. **Files kit follow-ups**: none open; #63 to #66 are done.
8. **Agents as principals with their own grants** (`docs/requests.md`,
   from isonomic-id): open, not started.
9. **Coupling**: a specs crate out of harness-core [nm].
10. **Memory** (#16 to #20): out of version 1. The store, the resolver
    and the fake (#15) are in harness-memory.
11. Milestone 0 gate items still open in `PROGRESS.md`: the schema freeze
    (9), and the report and smoke runs on the Intel Mac (12, 13).

## 2026-12-09 — `edit_file` never loses a change made since its read (#64)

`FileSystem::write` and `write_with` take `expect`, the text the caller
read. The service writes only if the file still holds exactly that text,
checked and written as one step; otherwise nothing changes and the error
is the new `files.changed`, which tells the model to read the file again.
`edit_file` passes what it read; `write_file` passes none. A host API
change (below). Tests: `files::contract` (a stale expectation, a file
that is gone, a matching one and its undo), `tests/files_race.rs`.

## 2026-12-09 — `search_files` goes on with `after` (#63)

`search_files` takes a fourth input, `after`: how many results the last
page showed. A page that does not hold every result ends with "N more.
Call again with after = M to go on." and pages cover the results with no
gap or overlap; a bad `after` is `tool.input`. A tool spec change: the
kit and skill specs grow by 65 bytes, and the kits-files-read,
kits-files-write and kits-web fixtures were regenerated. Tests:
`tests/files.rs`, `tests/files_caps.rs`.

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

## 2026-12-09 — Memory: the store, the resolver, the fake (#15)

No change to the event schema, the preset format or what any session
does. The `memory_ref` block and the `memory` event were already in
schema v1.

- **harness-memory**, a new crate with no I/O: `MemoryStore` (create
  and revise with immutable revisions, the latest 10 kept; a matching
  text in the same place, ignoring case and spacing, is a new revision;
  get by reference; plain-text search within places; delete with every
  revision; list per scope or container), `MemoryResolver`
  (`Resolved::Text` with the hash checked, or `Resolved::Deleted`), the
  limits (500 characters per memory, 2,000 memories per scope, readable
  errors that never quote the text), `salted_hash` (SHA-256 over the
  salt and the text, written here), `FakeMemoryStore` (ids `mem_0001`
  on, salts derived from id and revision, so runs repeat: for tests
  only; a real store draws each salt, at least 16 bytes, from a secure
  random source and deletes it with its revision), `contract`,
  and `MemoryKit` (name `memory`, no tools; a purge keeps memory).
- **harness-host** re-exports `MemoryStore`, `MemoryResolver` and
  `Resolved`; `MemoryHost.memory` is a `FakeMemoryStore` under the
  memory kit (`MemoryHostBuilder::memory`).
- **harness-toolkit**: the provisional `services::MemoryStore`
  (`recall`, `remember`) and `FakeMemory` are removed.
- **xtask deps**: harness-memory may depend directly on harness-core
  and harness-tools only.
- Tests: `harness-memory/tests/store.rs` (the fake passes the contract;
  a store that still resolves a deleted memory's text fails it, and so
  does one that hashes without a salt; the revision cap, a matching
  text, a delete, the limits, the hash), the SHA-256 vectors (896 bits;
  55, 56, 63 and 64 bytes) and
  `harness-host/tests/memory_store.rs`.

A scope's limit counts memories, not characters: "2,000 per scope" in
#15 is read as the 2,000 memories #19 sizes its budget for. A write's
`kind` (#16) is not in `Write` yet; the tools bring it.

### API changes other repositories must follow

1. **`harness_toolkit::services::MemoryStore` and `FakeMemory` are
   gone**: use `harness_memory::MemoryStore` (also
   `harness_host::MemoryStore`) and `FakeMemoryStore`. The engine's
   store implements `MemoryStore` and `MemoryResolver` and runs
   `harness_memory::contract::run`.
2. **`MemoryHost` gains the field `memory`**.

## 2026-12-09 — One kit trait; a MemoryHost builder

No change to the event schema, the preset format or what any session
does: every fixture replays as before.

- **harness-tools**: `Kit`, a set of engine tools with a lifecycle:
  `name`, `tools(app, session, class)`, `open`, `stop`, `stops_calls`,
  `end`, `forget`, `drop_sessions`, `heard`, `as_any`.
- **harness-toolkit**: `FilesKit`, `ShellKit`, and `Kit` for `WebKit` and
  `BrowserKit`. **harness-skills**: `SkillsKit`.
- **harness-host**: `Deps.kits`. The host's purge, archive, shutdown,
  cancel and the person's messages each loop over the kits once, in
  order: a purge still stops running tools, then ends the kits' work,
  then has them forget, then deletes blobs and logs. Choosing among
  `Access.also` scopes stays in the host. `MemoryHost::builder()`.
- Tests: `tests/kits_parity.rs` (a host built from the deprecated fields
  and one built from `kits` give equal logs, offers and purges over all
  five kits; the builder), `web_tests` (`heard` gets the content of each
  logged `user` event and nothing else, as the web kit does).

### API changes other repositories must follow

1. **`Deps` gains `kits: Vec<Arc<dyn harness_tools::Kit>>`**. Code that
   builds `Deps` adds the field. `files`, `skills`, `web` and `exec`
   still work but are deprecated (use `kits`; removed in a later
   release). The deprecation is in their docs only, not
   `#[deprecated]`, so a struct literal that names them builds without
   warnings. The kits the old fields stand for come before those in
   `kits`. To move: put `FilesKit::new(fs)`, `SkillsKit::new(store)`,
   `WebKit::new(egress, search)`, `Arc::new(BrowserKit::new(surface))`
   and `ShellKit::new(exec, grants)` in `kits` instead (that order
   keeps the tools' order), and set the old fields to `None` and
   `WebDeps::default()`.
2. **`MemoryHost::builder()`** (`.kit`, `.model`, `.profile`, `.clock`,
   `.config`, `.build`) is the way to build a `MemoryHost` with kits;
   the `with_*` constructors stay.

## 2026-12-09 — An answer needs a user-action token

`answer_question` takes `token: Option<UserActionToken>`, by the rules
approvals follow: minted only for an open question the caller may
answer (`MemoryHost::answer_action`), spent by one answer, void once the
question is answered or closed. Missing or bad: `MissingUserAction`,
checked last. New required `ScopeResolver::verify_answer_action`;
`user_actions::contract` covers questions. The SDK's `questions.answer`
must carry the token. No event change. Tests: harness-host
`tests/answer_tokens.rs`, `src/user_actions.rs`.

## 2026-12-09 — A user-action token decides one pending approval, once

Matches the SDK's change in isonomic-sdk#128. A token is for one
pending approval of one session and one decider, good only for that
decision and spent by it; every token for an approval is void once the
approval is no longer pending (decided, timed out, cancelled turn,
purge). `MemoryHost::user_action` mints only for an approval pending in
that session that the caller may decide, else a token that decides
nothing; tokens are opaque, so one built from the ids decides nothing.
`decide_approval` checks the caller before the token, so a refused call
spends none. `ScopeResolver::verify_user_action` states the contract;
`harness_host::user_actions::contract` checks it. No event or wire
change. Tests: harness-host `tests/user_actions.rs`, `src/user_actions.rs`.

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

## 2026-12-09 — An attachment's owner without its bytes (#147)

`BlobStore::meta` (owner, session, type, size; additive, its default
reads the blob) is what `send` asks to check an attachment's owner, so
the bytes are not read for it. Tests: `tests/blob_meta.rs`.

## 2026-12-09 — A session on the preset version that was checked

`Host::create_session_at(caller, checked, opts)`, additive: a session on
the `StoredPreset` the caller checked; `InvalidInput` if the caller would
now get another (newer, or an app's own over a built-in).
`session_preset(caller, session)` gives back the preset a session runs
on, for later checks. Tests: `tests/create_at.rs`.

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
5. **User-action tokens are single use** (2026-12-09). For the
   engine's `ScopeResolver`: mint only for a pending approval the
   decider may decide, bind the token to session, approval and decider,
   spend it on the first `true`, void every token of an approval once it
   is no longer pending, and run `user_actions::contract`.
6. **An answer needs a user-action token** (2026-12-09). For the
   engine: implement `ScopeResolver::verify_answer_action` by the same
   rules for open questions, and pass the token to `answer_question`.
   For isonomic-sdk (requested in isonomic-sdk#142): `questions.answer`
   carries a `user_action` token, and a call mints one for an open
   question, as `approvals.user_action` does for an approval. Until it
   does, every answer is refused, so this lands with that change.
7. **`FileSystem::write(at, text, append, expect, by)`** and
   `write_with(at, text, append, expect, by, keep)` (harness-toolkit,
   9 December). For the engine's `FileSystem`: with `Some(text)`, write
   only if `read` would return exactly that text for the file now (line
   endings and a byte order mark included), checked and written as one
   step; an append adds to that text. Else refuse with `files.changed`,
   change nothing and keep nothing for undo (a file that is gone is
   changed too). `files::contract` checks it.

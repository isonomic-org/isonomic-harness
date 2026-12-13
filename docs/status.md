# Status

Newest first. Every deviation from the Milestone 0 plan is stated here.
Entries for the Milestone 0 crates (step 0 through harness-host) are in
`status-milestone-0.md`; later entries are in `status-2026-11-15.md` (15
November and before), `status-2026-11-16.md`, `status-2026-11-28.md`
(27 to 29 November), `status-2026-12-06.md`, `status-2026-12-08.md` and
`status-2026-12-09.md` (the earlier entries of 9 December).

## What is left, in priority order

"Design" is "Tool kits: architecture v0.3", which is not in this
repository. "Review" is `docs/architecture.md` on the branch
`docs/architecture-review` (not merged). [nm] marks a change to the
session event schema or the SDK wire.

1. **Other repositories follow this revision**: the list under
   13 December below. Until isonomic-sdk carries a user-action token
   on `questions.answer`, a host on this revision refuses every answer.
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
6. **Cost per step**: planning without cloning the log
   (P2), incremental indexes and history (P1), a better token estimate
   (C1), a stable prefix (C2).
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
10. **Memory** (#16 to #20): out of version 1. The store, the resolver
    and the fake (#15) are in harness-memory; the memory kit has no
    tools yet.
11. Milestone 0 gate items still open in `PROGRESS.md`: the schema freeze
    (9), and the report and smoke runs on the Intel Mac (12, 13).

## 2026-12-13 — Components a session is offered; at most 3 shows and 2 asks a turn [nm]

`CreateOptions.components` takes the show and ask components an app can
draw and, from a first-party app only, its catalog text (at most 4096
bytes). The set is checked at creation, recorded as `session.start`'s
new optional `components` (a change to the session event schema, within
revision 1; every existing log and fixture is unchanged byte for byte),
and kept after a restart and for forks. Of the preset's display and ask
tools only those in the set are offered; the catalog is a section of
`system(preset)` while one is. The turn rule: a fourth display call in a
turn gets `display.limit` and shows its fallback text (nothing, if it
has none), a third ask call gets `ask.limit` and "Ask in words
instead."; an ask that reached the app uses its slot however it ends. An interactive preset may
list 5 ask tools (was 4). The chat preset (version 9) adds the rules on
asking to its tools section. See `docs/components.md`.

Deviations: the per-turn limits are fixed (3 and 2), not preset keys.
The `display` and `asks` fixtures keep a turn over the limits, as a host
before them recorded it; the new `components` fixture shows the limits.

For other repositories: isonomic-sdk carries `components` on
`sessions.create` and names `SessionStart.components` and
`CreateOptions.components` where it builds them; the conversation kit
sends the set and its catalog, and draws a `display.limit` result as the
call's fallback text.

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

## 2026-12-09 — `edit_file` never loses a change made since its read (#64)

`FileSystem::write` and `write_with` take `expect`, the text the caller
read. The service writes only if the file still holds exactly that text,
checked and written as one step; otherwise nothing changes and the error
is the new `files.changed`, which tells the model to read the file again.
`edit_file` passes what it read; `write_file` passes none. A host API
change. Tests: `files::contract` (a stale expectation, a file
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
`tests/files_undo.rs`, and the contract's listing row. New error codes: `files.nothing_to_undo`,
`files.not_undoable`.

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
`harness_host::user_actions::contract` checks it. A decision or an
answer the session did not take, because another got there first or the
session failed, is no longer answered as done: `AlreadyDecided` for a
decision, `NotFound` for an answer, `SessionFailed` for either. No event
or wire change. Tests: harness-host `tests/user_actions.rs`,
`src/user_actions.rs`.

## 2026-12-09 — A session on the preset version that was checked

`Host::create_session_at(caller, checked, opts)`, additive: a session on
the `StoredPreset` the caller checked; `InvalidInput` if the caller would
now get another (newer, or an app's own kept under a built-in's id).
`session_preset(caller, session)` gives back the preset a session runs
on, for later checks. Tests: `tests/create_at.rs`.

## 2026-12-07 — State that survives a restart

Three things a restarted host used to lose or read whole. The event
schema gains one optional field [nm]; the preset format is as it was.

- **Presets** (harness-host `presets.rs`): an app's presets are kept in
  a `PresetStore` (`Deps.presets`; `MemoryPresets` in memory), every
  version, valid or not. `put_preset` writes the store first. The host
  reads the store once, before its first call that needs a preset, and
  checks each text against the ceiling it has now. A stored session
  loads on the version it was created from; a built-in whose version
  moved on runs on the built-in of the same name. Before, an app's
  presets were gone after a restart and its sessions ran on `chat`. Now
  a session whose preset is not kept does not load
  (`HostError::PresetMissing`), and never runs on another.
- **Preset names**: a session records its preset's id and version only,
  so an app may not store a preset under a built-in's id (an `id`
  diagnostic, not stored). One kept that way earlier is listed with
  that diagnostic and runs no session, and while an app has a preset of
  a session's name a built-in never stands in for it.
- **Removing an app**: a purge deletes sessions and keeps the app's
  presets, so an app that goes on creates sessions as before.
  `Host::remove_app` (shell only) is a purge that also deletes every
  preset the app stored, from the store and the host, inside the purge,
  so no session made from one of them is left. Meanwhile the app stores
  no preset; while a version is being stored the app is not removed.
  A removal that failed, or was dropped while the store deleted, lets
  the app store no preset until a removal ends; a dropped one leaves
  the host holding none of the app's presets.
- **Limits** (harness-core, harness-host): the limits a session is
  created with (`CreateOptions.limits`) are recorded as `limits` on
  `session.start` and read from the log when the session loads; a fork
  carries its parent's. Schema revision 1 stands: a session without
  limits of its own writes no field, and every fixture is unchanged
  byte for byte (`docs/schema.md`, "Limits on `session.start`").
- **Registry rows** (harness-log): `SessionStore::get_meta(session)`
  reads one row, and `list_meta(owner, after, limit)` answers a page in
  ascending order of session id. `all_meta` reads every page, 256 rows
  at a time, and refuses a store whose pages do not move on. The host
  loads a session and a fork's parent from one row.
- Choices. The preset store is required, so no engine runs without
  saying where presets live. One version of a preset is written at a
  time: a second `put_preset` of the same preset meanwhile is refused
  with a `version` diagnostic. A preset that no longer fits a tightened
  ceiling runs no session (`InvalidPreset`) until the ceiling allows it
  again. Limits are recorded as the caller gave them, not as tightened
  by the preset.
- A kept record that `put_preset` would refuse runs no session either:
  a text over the input bound, or one that names another id or version
  than it is kept under.
- Tests: harness-log `tests/registry.rs`; harness-core `tests/schema.rs`;
  harness-host `tests/presets_restart.rs`, `tests/presets_kept.rs`,
  `tests/restart.rs`, `src/inner_tests.rs`.

# Status, later entries of 9 December

Moved from `status.md` unchanged. Newest first.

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

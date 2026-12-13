# Status

Newest first. Every deviation from the Milestone 0 plan is stated here.
Entries for the Milestone 0 crates (step 0 through harness-host) are in
`status-milestone-0.md`; later entries are in `status-2026-11-15.md` (15
November and before), `status-2026-11-16.md`, `status-2026-11-28.md`
(27 to 29 November), `status-2026-12-06.md`, `status-2026-12-07.md`,
`status-2026-12-08.md`, `status-2026-12-09.md` (the earlier entries of
9 December) and `status-2026-12-09-late.md` (the later ones).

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
## 2026-12-13 — Agent memory (#15 to #20)

What is stored, recalled and forgotten, scoped per app and agent, and
the host calls the SDK's memory interface uses (`docs/memory.md`). No
change to the session event schema: the `memory_ref` block, the
`memory` event, `contains_memory` and `memory_policy` were already in
v1, and harness-core is unchanged.

- **harness-memory**: `MemoryKind`, `Origin`, `Source`, `pinned` and
  `uses` on a memory; `MemoryStore::pin` and `used`; the context block,
  its ranking and the profile budgets (`block`); the sensitive
  classifier (`sensitive`); `SqlMemoryStore` over the engine's
  `SqlDatabase` and `Salts`; `MemoryKit::over` and `with`.
- **harness-policy** `memory` and `never_store`: the tools' rules in
  order, the evidence rule (a span of the person's words that shares a
  word with the memory), the never-store detectors, the read-shared
  rule and what each session class may write.
- **harness-preset**: `[memory] enabled, tools`.
- **harness-log** `recall`: references resolved to framed notes, the
  `[memory deleted]` and `[memory withheld]` markers, `RefTexts` and
  `ModelRequest.redacted`.
- **harness-loop**: the context record and each step record the memory
  policy; a change is checked (rules 1 to 4) before it asks, and its
  `memory` event follows its result.
- **harness-host**: the three memory tools, the block in each turn's
  context, references resolved before each model call, the memory
  calls (`memory_list`, `memory_get`, `memory_put`, `memory_pin`,
  `memory_forget`, `memory_reset`), and audit records without text.
- **xtask**: the memory fixture; `replay` counts redacted requests and
  traces each to a deletion; a report row for the block over 2,000
  memories (20 ms budget).
- **Agents**: a session's agent is its preset within its app
  (`Place::agent_of`). With app memory it reads and writes its agent's
  notes in every session class; the host calls name the agent
  (`MemoryQuery.agent`, `MemoryPut.agent`, `memory_reset(.., agent)`).
- **One block per request**: only the newest turn's memory block goes
  to the model; earlier context records keep their text. A block cut to
  the budget says how many more are saved. A memory a day old or more
  carries its age, counted from the request's step
  (`ModelRequest.as_of`, not encoded), so replay gives the same bytes.
- **After a restart** a session's log shows what memory it read: one
  that read memory it may not change still writes none.
- **Audit**: pin and unpin are recorded, and every memory record names
  who made the change (the person in the shell, or the app).

What other repositories must follow:

1. **Engine**: implement `SqlDatabase` and `Salts` (or bring a store
   that passes `harness_memory::contract`), and put
   `MemoryKit::over(store)` in `Deps.kits`.
2. **Engine**: answer `ScopeResolver::memory_grant(app)` (by default
   `None`: memory off).
3. **isonomic-sdk**: map `HostError::Memory { code, message }`, and
   carry the memory interface onto the six host calls.
4. **Code that builds these values** names the new fields:
   `Input::User.memory`, `ToolDone.memory`, `Config.memory`,
   `ModelRequest.redacted` and `as_of`, `Placed.more`; a
   `MemoryResolver` answers `Resolved::Text { text, at }`.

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

Deviations: the per-turn limits are fixed (3 and 2), not preset keys
(since the entry above, a preset may tighten them). The `display` and
`asks` fixtures keep a turn over the limits, as a host
before them recorded it; the new `components` fixture shows the limits.

For other repositories: isonomic-sdk carries `components` on
`sessions.create` and names `SessionStart.components` and
`CreateOptions.components` where it builds them; the conversation kit
sends the set and its catalog, and draws a `display.limit` result that
has a `display` outcome as the call's fallback text (one with none
draws nothing).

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

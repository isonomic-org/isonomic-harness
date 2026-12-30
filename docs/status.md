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
`status-2026-12-27-tools.md` (the other entries of 27 December) and `status-2026-12-28.md` (the memory entries of 28
December).


## 2026-12-28: agents (package 09), first part

Built: schema revision 10 (`session.rewind`, `session.start.flags` and
`depth`, `session.status.mode`, `system.untrusted`, fork reason
`rewind`, scope kind `session`); the to-do list and plan read back from
the log, with limits; notices before a step, the stale list notice and
the open items kept by a summary; `ask_user` limits and the skip rule;
the short offered ask schemas; the `delegate_task` spec, the `agents`
kit in harness-toolkit (`child_tools`, the report, `FakeHelpers`); the
class rule and the plan mode rule in harness-policy, `child_limits`;
`[delegate]` and the built-in preset `delegate`; plan mode in the loop
and `Host::set_mode`, with the review on `plan`.

Deviations:

- `Input::TextNotice` carries a text notice: `Input::Notice` already
  carries the engine's notices. A turn's notices follow its `user` and
  context events, not `turn.start`.
- `agents.v1.json` holds `session.rewind`, `mode` and `rewind_what`;
  the new fields are in `events-session.v1.json` and
  `events-tool.v1.json`. An extra fixture, `rewind`, covers the new
  event; `components` changes with `asks` (both offer ask widgets).
- `ask_review` (widget tier) is offered with its strict schema.
- The review question carries no plan text (a question has no detail
  field); a closed review returns its text and the turn goes on.
- The `delegate` preset keeps `[context] link = true` (date and
  language need it); `Input::Delegate` opens its turn with no request
  context. A mode change keeps the status as it stands.
- T-AGT-16-3 is a harness-toolkit test (`child_tools` lives there);
  T-AGT-17-1 counts `acts_outward` on scope `web` as a read, as
  `reads_only` does; T-AGT-08-2 uses stop `stopped` for its fifth case
  (`cancelled` gives the call's cancelled result).
- Extra public items: `lists::{todo_spec, plan_spec, STALE_LIST}`,
  `kits::agents::errors::ALL`, `notice::Notice::plain`,
  `HelperRequest::new`.
- Second part (same day): the host's helpers, `stop_child`, helper
  listing, `turn_changes`, the rewind calls, the attention feed,
  interrupted sessions and `RESTARTED`, the `agents` contract suite,
  the fixtures `delegate-basic` and `delegate-child`,
  `docs/host-api-agents.md`. Its deviations:
  - Tokens use `Target::Rewind { before, what }` and
    `Target::RewindUndo { rewind }` (the plan's `ActionKind`).
  - A delegated call denied by `for_class` has outcome `denied` (the
    tests say `error`), as every policy denial.
  - `recover()` counts the sessions it loaded, finished ones too
    (T-AGT-24-1 asserts 4).
  - `turn_changes` counts only `run_command` results with outcome ok;
    T-AGT-20-2 runs `changes_of` on events, T-AGT-06-3 is an in-crate
    test (meters have no public reader). `ChildScript` is not `Eq`.
  - An undo kept by `FileSystem::undo_keep` never holds back an earlier
    undo and is not listed as a change (needed to walk a turn back).
  - A rewind preview counts a change as undone when a newer change of
    the same path in the walk is.
  - Continuing an interrupted turn with no partial reply opens the turn
    without a prefill (the loop and `request_for` agree).
  - No `ChildDone` attention item and no `session.status` ask-wait item.
  - Completion notices (AGT-22) are the `process.ended` notices of
    package 05; `completion_notice`, its four-per-step cap and the lost
    notice are not built; T-AGT-22-1 to 22-4 are left out.
  - Extra public items: `AttentionFeed::ready`, `MemoryHost` keeps
    `action_token(caller, session, Target)`.
  - Left out (V2 features): T-AGT-25-1 to T-AGT-31-1.
- Review fixes (same day). Their deviations:
  - A helper's preset is the built-in `delegate` cut by its parent's:
    the parent's `[policy] deny` rules and `[web] deny` sites are added,
    `[web] allow` is the parent's (or the sites both list), autonomy is
    the stricter and `allow_outward` keeps only tools both list.
  - Helpers' tokens and cost count toward the parent's turn limits, not
    only its session meter: the next helper's share is cut from what the
    turn truly has left, a helper is refused (`delegate.failed`) when
    nothing is left, and the parent's turn ends with the budget stop
    after the step in which the sum reached the limit. Helper steps do
    not count toward the parent's step limit.
  - `stop_child` for another app's session is `NotFound`, as every
    other call (T-AGT-09-3 and rule 6.2 say `Unauthorized`).
  - Archiving a session archives its helper sessions too, and
    unarchiving unarchives them.
  - A real rewind whose file walk fails part way still records the
    rewind (what was undone so far) before it answers the error.
  - The delegation check runs before the helper's session is stored;
    no public call reaches its refusal today, so no test does either.
  - Extra public item: `ToolResult::meta_str`.

API changes other repositories must follow: the ask widgets are offered
with short schemas and new descriptions (`AskSpec.offer`); `ask_user`
takes at most 500 characters and 2 to 5 options of 1 to 80, ids `1` to
`n`; `harness_loop::Input` gains `TextNotice`, `Delegate` and `Mode`;
`Preset` gains `delegate`; a built-in preset `delegate` exists.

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
    13 to 17 of package 09 (28 December, above).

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

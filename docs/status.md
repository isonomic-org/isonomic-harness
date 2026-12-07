# Status

Newest first. Every deviation from the Milestone 0 brief is stated here.
Entries for the Milestone 0 crates (step 0 through harness-host) are in
`status-milestone-0.md`; later entries are in `status-2026-11-15.md` (15
November and before), `status-2026-11-16.md` and `status-2026-11-28.md`
(27 to 29 November).

## What is left, in priority order

This list drives the next job. "Design" is "Tool kits: architecture v0.3",
which is not in this repository: a worker needs its text for those rows.
"Review" is `docs/architecture.md` on the branch `docs/architecture-review`
(not merged). [nm] marks a change that needs the needs-master label.

1. **State that survives a restart**. Open choice: a preset snapshot in
   the log [nm], or a `PresetStore` trait so a session never falls back
   to `chat`. Then the limits and the catalog text in `session.start`
   [nm]; `get_meta` and a paged `list_meta`. The meters are already
   rebuilt from the log.
2. **Shell kit, what is left** (#52): `send_input` is not built. The
   engine's backend runs `shell::contract` and brings the tests that
   need real processes; a preset that names `shell` in `[kits]` is the
   app's.
3. **Web and browser kits, follow-ups** (#53 shipped the kits; see the
   entry below): no built-in preset names `web` or `browser` yet.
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
   bound to the input and used once [nm]; a session approval narrower
   than the folder; the input guard below the top level; whether Views
   may answer questions; the turn inbox closes turns by recursion as
   calls did; hung tasks; fork and decode hygiene. A personal skill's
   name, in
   the catalog section or in a refusal that lists the offered skills,
   does not set the untrusted flag; loading it does.
7. **Files kit follow-ups** (#63 to #66): the rest of a search, an edit
   racing a write, undo out of order.
8. **Agents as principals with their own grants** (`docs/requests.md`,
   from isonomic-id): open, not started.
9. **Coupling** (review phase 4): a specs crate out of harness-core [nm],
   one `Kit` trait, a `MemoryHost` builder.
10. **Memory** (#15 to #20): out of version 1.
11. Milestone 0 gate items still open in `PROGRESS.md`: the schema freeze
    (9), and the report and smoke runs on the Intel Mac (12, 13).

## 2026-12-06 — Web and browser kits, the search provider (#53)

No change to the event schema or the preset format. The host API gains
`Deps.web` [nm]. Everything is in `docs/kits-web.md`.

- **harness-core**, new module `kits::web`: specs for `read_url`,
  `web_search`, `page_open`, `page_read`, `page_act`, `page_close`; the
  kept names `screen_read` and `screen_act` (specs of kind `cell`, never
  registered); the `web.*` and `browser.*` codes.
- **harness-toolkit**, new modules `web` and `browser`: `Egress` (check
  and pin an address, then read from what was checked), `SearchProvider`
  and `Surface`, each with a fake and a contract suite; the two web tools
  and the four page tools; a pure address parser and classifier. A fake
  fetcher that looks a name up again fails the egress suite. `read_url`
  looks a name up only when the call runs, never before it is allowed.
- **harness-host**, new module `web`: registers the tools the services
  allow (`web_search` only with a provider), tells the web kit which
  addresses the person wrote (as each message is logged, and from the
  log on load and fork),
  closes a purged session's pages, and refuses a client tool under a
  kept name.
- **harness-policy**: an approval for an action on a site may be
  remembered for the session, never longer, although the action cannot
  be undone. Every other verdict and offer is as before.
- **Fixtures**: kits-web and kits-browser, replayed through the tools.
  The thirteen existing fixtures are unchanged.
- Tests: harness-core `kits::web`; harness-toolkit `tests/web.rs`,
  `tests/web_address.rs`, `tests/browser.rs`, `tests/browser_caps.rs`,
  `tests/web_fixture.rs`; harness-host `tests/web_kits.rs` and
  `web_tests`; harness-policy `verdict_tests`.

For other repositories: `services::Egress`, `FakeEgress` and `Page` are
gone, replaced by `web::Egress` with `check` and `read`; `Deps` has the
required field `web` (`WebDeps::default()` offers none of the tools);
the engine implements `Egress`, `SearchProvider` and `Surface` and runs
`web::contract` and `browser::contract` over them.

Left for later: calls of one model reply are judged together, so an
outward call beside the session's first private read in one reply runs
(as before this change, for every tool). The addresses a person wrote
are held in memory, the newest 256 a session.

## 2026-12-06 — The shell kit

`run_command`, `process_read` and `process_stop` (#52; `docs/kits.md`,
"The shell kit"). No change to the event schema or the preset format.
Host API, additive [nm]: `Deps.exec`, an optional `ExecBackend`.

- **harness-core**, new module `shell`: the three specs, the limits
  (2,000 characters, a wait of 1 to 120 seconds, 10 by default, four
  processes) and the `shell.*` codes. `kit_spec` finds them.
- **harness-toolkit**, new module `shell`: `ExecBackend` with
  `Confinement`, `ScriptedExec` (the fake), `shell::contract`, the
  danger mark (`shell::danger`) and the tools (`shell_kit`).
- **harness-host**: registers the kit when it has a backend and grants;
  passes a cancelled call's stop to the kit; a purge ends the purged
  sessions' processes first. A session without `run_command` is offered
  no process tool. `MemoryHost::with_backends`.
- **harness-testkit**: the kits-shell fixture, appended to the manifest;
  every other fixture is unchanged byte for byte.
- Choices. The contract lives in harness-toolkit beside the trait, as
  the files and grants contracts do. The stop-at-any-moment invariant is
  walked over generated sequences from a fixed generator, with no
  property-testing dependency. The suite's commands are plain shell, so
  a backend that runs real ones needs no script. `wait_seconds` outside
  its limits is brought to the nearest one instead of refused. A path
  the grants do not name fails with the files kit's `files.not_linked`
  and `files.outside_folder`. An allowed "once" is recorded with no
  `remember`, as the host records every "once".
- Fixed since. The danger mark reads `>&` as a redirect, so a download
  piped into a shell past `2>&1` is marked as one, and skips the value
  of a prefix's flag (`sudo -u root`, `nice -n 10`, `xargs -n 1`), so
  the program after it is found. A call stopped just after its command
  became a process takes the run's result and ends that process by id;
  `ScriptedExec` has `Step::Late` and `deadline` to show it. `shutdown`
  and archiving a session end the processes (`ExecBackend::end`).
- Not here: a backend that runs commands (the engine's), so no test in
  this repository starts a process.
- Tests: harness-core `shell`; harness-toolkit `shell::contract`,
  `tests/shell.rs`, `tests/shell_stop.rs`, `tests/shell_danger.rs`,
  `tests/shell_fixture.rs`; harness-host `tests/shell_kit.rs`,
  `src/inner_tests.rs`.

## 2026-12-06 — `skill_save`

The agent can write down what it learned as a skill (`docs/skills.md`,
"Saving a skill"; #51). No event kind or field is added or changed and
the preset format is as it was (`[skills] save` was already read). What
does change for a reader of a log: harness-core has one more tool spec,
so a session whose preset allows saving lists `skill_save` among its
offered tools, and the skills-basic fixture's bytes differ from its first
step on.

- **harness-core**: the `skill_save` spec (`name`, `description`,
  `text`; `modifies_data` on the scope `skills`), `SKILLS_SCOPE_ID`.
  `SkillToolSpec` gains `effects` and `scope`. The skill specs have a
  snapshot of their own (`tests/snapshots/skills.json`): the one file was
  at the size limit.
- **harness-skills**, new module `save`: the call's checks, the
  `SKILL.md` it writes, the access (the whole text as preview, not
  reversible, once only). `SkillKit::open_with` says whether a session
  may save.
- **harness-host**: `skill_save` is offered when the preset has
  `save = true`, with or without a catalog. A call on the scope `skills`
  always asks: the grants are not consulted and nothing is remembered.
- **harness-testkit**: skills-basic ends with a save that asks and is
  denied. The fixture's first step now offers `skill_save`; the other
  fixtures replay as before.
- **harness-skills**: a name a personal skill holds in any state is
  refused before the person is asked (`SkillStore::taken`), and the
  characters that do not show cover fillers, blanks, variation
  selectors and separators, at the ends of a field too.
- A description folds only the plain space, the tab and the line
  break. Inside the line every other space that takes room stays the
  character it is; at the ends of a field any space is dropped before
  the person is asked. A description of spaces alone is refused.
- Choices 45 to 52 in `docs/kits-deviations-skills.md`. Open there: the
  16 KiB limit on the text.
- Tests: harness-skills `tests/save.rs`, `tests/save_description.rs`,
  `tests/tool_checks.rs`,
  `tests/fixture.rs`, the contract; harness-host `tests/skill_save.rs`.

### API change other repositories must follow

**`SkillStore::propose(app, folder, document, now)` is a required
method** (harness-skills). For the engine's store: keep the document as a
personal skill that is off and not approved, replace nothing
(`skills.exists`), refuse a document that breaks the format or names
another folder (`skills.invalid`), and answer the content's hash.
`store::contract` checks it. The store must take this write only from a
call the person allowed; the host asks every time.

**`SkillStore::taken(app, folder)` is a required method.** It answers
whether a personal skill is kept in that folder in any state (on, off,
or proposed and not approved), and nothing else about it. The tool asks
it before the person is asked. `store::contract` checks it.

Not in this change: a way for the person to see proposed skills and
approve them is the store's and the window's; nothing here lists them.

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

## 2026-12-06 — Stale stream input, untrusted content, purge; meters that survive a restart

No change to the event schema or the preset format. API changes are
marked.

- **harness-host**: a failed session starts no model stream, tool or
  resolve. Before, a request still queued when a loop panicked was sent
  after its session's streams had been cancelled, and nothing cancelled
  it. The check and `stop_work` share the token lock.
- **harness-loop** (API change): `Input::Model` and `Input::ModelError`
  name their step; one for a step that is not the running one is dropped,
  so what a stream delivers after a cancel never reaches a later step.
- **harness-log, harness-compact**: the "not shown" note stands beside
  the newest summary a model wrote, in one message, and never replaces
  it. A log with only notes, or with a summary after a note, rebuilds
  its requests byte for byte as before. `SUMMARY_TOKENS` is one constant
  for the loop and the planner. The window is checked again after a
  summary by the next step's plan, as it was.
- **Untrusted content**: `register_client_tools` adds
  `ingests_untrusted_content` to the tools of an app that is not
  first-party (a View or third-party code), ask tools included; under
  `strict` such a tool now asks. A skill tool's result that carries a
  personal skill's text sets the untrusted flag, read from the result's
  `meta` (`root`, `roots`), live and on resume. harness-core gains
  `skills::personal_text` and no spec changes.
- **Purge**, new module `purge` in harness-host: also clears the
  app's audit records and meter and the files kit's pre-images. While it
  runs the app creates and opens no session (`NotFound`), and a purged
  session saves and publishes nothing more; an append that lands after
  is purged again, and so is a row written after. Only the shell
  purges (an app gets `Unauthorized`). A session whose load read the
  store before a purge ended is not kept. A purge a store fails drops
  the sessions it stopped from the host and keeps their rows for the
  next purge (pre-images and blobs go first, logs and rows last).
  **harness-toolkit** (API change):
  `FileSystem::forget(sessions)`, required, in the contract suite.
- **harness-tools**: `limit_output` measures every block. A result over
  the limit keeps the other blocks that fit in half of it, names the rest
  in a line of text, and cuts the text.
- **harness-preset**: `allow_outward` in an app's preset passes only a
  ceiling of `trusted`.
- **harness-loop**: batches are dispatched in a loop; only the first 64
  calls of a step run, the rest get `tool.too_many`.
- **harness-host**: `MemoryBlobs` ids come from a counter. A loaded
  session's meter and its app's are rebuilt from the `step.end` usage in
  its log, and run from the session's creation; no schema change.
- **xtask**: the no-I/O scan reads `use` trees and paths, so
  `use std::{fs, ..}`, a glob, an alias and `io::stdout` are found,
  a glob or alias of an imported module too (`use io::*`).
- Choices: a second purge of an app while one runs waits for it (see
  the entry above). A
  purge keeps no audit record of itself. An app's meter holds the usage
  of the sessions loaded so far: all of them after `recover()`. A log
  with a note after a summary now rebuilds its later requests with both. Not done, and why: see item 7.
- Tests: harness-host `tests/purge.rs`, `tests/purge_races.rs`,
  `tests/restart.rs`,
  `tests/faults.rs`, `src/inner_tests.rs`; harness-loop
  `tests/untrusted.rs`, `tests/window.rs`, `tests/turns.rs`,
  `tests/calls.rs`; xtask `scan`.

## 2026-12-06 — Faults: a sealed log, a free flush, the flags on a failed call

The first items of the review's phase 1 (R1, R4, R5, R8, S1). No change to
the event schema, the preset format or any host signature.

- **harness-loop**: a fault (`Input::Fail`) drops the queued messages
  before it closes the turn. Before, closing the turn claimed the next
  message and wrote `turn.start`, `user` and `step.start` that nothing
  closed (R1).
- **harness-loop**: a call that ran and returned an error sets the
  session's data flags with its effects, as an ok result does: an error's
  text can carry untrusted content (S1). A call that was denied, refused
  before it ran or cancelled sets none. A resumed session reads the same
  from its log: an error result with a `duration_ms` ran. This includes a
  kit call the host refused at run (`grant.revoked`), which fails closed.
- **harness-host**, new module `flush`: the right to flush a session is
  given back when a flush panics or is dropped (R4). A panic inside a
  flush fails the session (`host.panic`) instead of leaving it stuck.
- **harness-host**: an append the storage could not take
  (`StoreError::Backend`) is tried three times. When it still fails, or
  the sequence is refused, the session's model streams are cancelled,
  what was not saved is given up, and the loop is rebuilt from the log
  with its turn sealed as failed (`store.append`), so subscribers get
  `turn.end(failed)` and `session.status(failed)` (R5). The rebuild
  happens once per session; if the store refuses that too, the session
  stays failed in memory and the next load seals it as interrupted.
  Nothing is published that the store did not take. A loop panic now
  cancels the session's model streams too.
- **harness-host**: `recover()` goes on past a session it cannot load and
  returns how many loaded (R8).
- Two audit kinds, both with `seq` 0: `session.fault` (the code, then the
  storage's or the panic's own words, which the person never sees) and
  `session.recover_failed`.
- Choice: the review asks to "publish failed" when an append fails. The
  status is published only once the store has it, to keep
  persist-then-publish; a store that stays down gets the audit record.
- Tests: harness-loop `tests/faults.rs`, harness-host `tests/faults.rs`.

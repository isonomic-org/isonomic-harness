# Status

Newest first. Every deviation from the Milestone 0 brief is stated here.
Entries for the Milestone 0 crates (step 0 through harness-host) are in
`status-milestone-0.md`; later entries are in `status-2026-11-15.md` (15
November and before), `status-2026-11-16.md`, `status-2026-11-28.md`
(27 to 29 November) and `status-2026-12-06.md` (the oldest of 6 December).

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

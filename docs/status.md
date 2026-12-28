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
December), `status-2026-12-23.md` (23 December) and
`status-2026-12-27.md` (the fixes of 27 December before #180).
`status-2026-12-27.md` (the fixes #178, #181 and #182 of 27 December).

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
12. **Permissions, what is left**: the fixture `permissions` and the
    tests that read it (T-PRM-02-2, 02-3, 22-3, 24-2), once the request
    context carries the screen, instructions and transcript tail; the
    shell's cards for `policy.*` refusals and the Activity view of the
    new audit kinds.
13. **Files, what is left**: the engine's service and reader run the two
    suites; the app shows `session_changes` and the Undo control.

## 2026-12-27 — A question left for a new message reads as moved on (#172) [nm]

A message the person sends while an `ask_user` question is open now
closes that question: the `answer` is by the host, `skipped`, with the
new optional `reason: moved_on`, and the call's result tells the model
the person wrote instead (`runtime::MOVED_ON`). The turn goes on to a
short close and the message then has its own turn, as for an ask widget
left `moved_on`; this holds for a question kept across a restart too.
Skip still writes no reason, so every older log reads the same.

**Schema revision 7** (with #180): `reason?` on `answer`
(`harness_core::AnswerReason`). No fixture changes. An app draws an
answer with `reason: moved_on` as "wrote instead", not "Skipped", and
need not send Skip before the message.

## 2026-12-27 — A reply cut by a crash keeps what was written (#180) [nm]

While a reply streams, what the live channel showed of it is saved every
3 seconds by the session's clock as an `assistant.partial` event, so a
call written as text is never saved or sealed as reply text, and a retry
saves its own reply from its first byte; the step's `assistant`
or `attempt` replaces the saves, so a reply under 3 seconds writes none.
When the app or the engine is killed mid-reply, the restart seals the
open step from its saves as an `assistant` with stop `interrupted`
(what streamed after the last save is lost), then the `attempt` and the
turn end `interrupted` as before. The reply is model history, cut off
rather than stopped by the person, and continue extends it.

**Schema revision 7**: the event `assistant.partial` and the stop value
`interrupted` (`docs/schema-revisions.md`). Fixture `reply-cut` is new;
no other fixture changes. API: `harness_core::{AssistantPartial,
PARTIAL_SAVE_MS, extend_reply, unsaved_reply, reply_mark}`,
`StopReason::sealed`, `harness_tools::LiveReply`. A re-run paces a
saved reply to the same saves (`Reply::Paced`, `MemoryHost::next_wake`).
An app draws `interrupted` as cut off, with Retry
or Continue, never as "You stopped this response".
## 2026-12-27 — A tool call written as text is made as a call, never shown as a reply (#185)

A model that writes a call in its reply text instead of making it, as
`<tool_call><function=react><parameter=emoji>…</parameter></function></tool_call>`
or `{"name": .., "arguments": ..}` in those tags, or as a reply that is
nothing but such an object naming an offered tool, has the call taken
out of the reply before it is recorded and made as a call
(`harness_tools::repair::text_calls`, `harness_loop::calls::text`).
The call goes through every step a call goes through; its result says
`meta.repaired: "text"`. One to a tool not offered, or that cannot be
read, is answered `tool.unknown` or `tool.input`, so the model is told.
While a reply streams, only text every reading of the finished reply
keeps is shown, so the live text is the start of the recorded text;
text after a call shows too, and the reading goes on from where it
stopped, so a long reply streams in time with its length. Code, fenced
(backticks or tildes) or inline, is never read for calls
(`docs/tools.md`). A re-run from the log gives such calls back as reply
text, so the session re-runs to the same log.
No schema revision, no new code or wire call: the recorded reply holds
the text without the call, as a reply cut for repeating itself does,
and existing logs replay byte for byte.

## 2026-12-27 — Files: paged reads, guarded edits, search that goes on, undo for the person [nm]

The second files round (`docs/kits-files.md`). Reads give versions and
windows up to 64 MiB; a rewrite needs a whole read, and a change to a
file in another state than the session saw is refused. Searches take
wildcards and a pattern subset, go on from a cursor and show context
when short. Edits re-indent, hint at near misses, refuse left-out
placeholders, warn when JSON stops parsing and report a diff. Documents
and notebooks read as text; long attachments are read on demand from
`Attachments`. Secret-like files ask every time. The person can undo one
change and list what a turn changed.

**Schema revision 6**: the approval rule `sensitive`. Fixtures
`files-guard` and `files-attachment` are new; `kits-files-read`,
`kits-files-write`, `kits-web`, `tools-find` and `tools-coerce` change
(`fixtures/CHANGES.json`). Deviations: `docs/kits-deviations-files.md`.

API changes other repositories must follow:

- `FileSystem` gains `open`, `read_window`, `version`, `find`, `write_if`,
  `undo_check` and `undo_keep`, each with a default; `FileSystem::search`
  and `files_kit(fs)` are deprecated (`FilesKit::new`, `with_reader`).
- `DocumentReader` is a new trait; the engine's service runs
  `contract::v2::run_v2` and its reader `run_reader`, naming its skips.
- The rule `sensitive` only adds an ask and loosens nothing.
- `Host::undo_change`, `Host::session_changes`, `UndoReport`,
  `ChangedFile`, `ChangeState`, `HostError::Tool`, `Target::Undo`;
  `FilesKit::protect`, `reader`, `attached`, `has_attachments`, `undone`.

## 2026-12-27 — Shell: input to running commands, waits, notices, limits and the person's own controls [nm]

The shell package (`docs/kits-shell.md`). `process_write` types text and
a key into a running command started with `input`, and asks like a
command; a password prompt is refused for the model and left to the
person. `run_command` takes `wait_seconds` 0 to start in the background
and returns as soon as a command is seen waiting for input;
`process_read` waits up to 60 s for output and ends when the person
writes. Processes have a life, silence and kept-time limit. Output is
cleaned, cut 40 to 60 around a line that names the kept result, and kept
whole in the result store. A process that ends unread becomes a notice
line in the next request; a restart's lost processes are named once. The
person lists, stops, interrupts, reads and types into processes through
the host and sees live output. The system text names the shell. The
contract has 32 cases over capabilities, with canaries.

**Schema revision 5** (`docs/schema.md`): `process.ended`,
`process.stopped`, `process.typed`. The fixture `kits-shell-input` is new;
`kits-shell`, `tools-contract` and `tools-find` change where the shell
specs, the new result meta (`limits`, `terminal`, `waiting`, `ended`) or
the tool list are recorded (`fixtures/CHANGES.json`).

Deviations: the person's token target is `user_actions::Target::ProcessInput`
(the host's token type), not a policy action kind; a held notice is
written when its step ends, not only before the next `step.start`; the
host takes notices after each fed input in `apply` and in `tick`; a kept
result's id is the call id; `ShellKit::shell_tools` names the four tools
(`Kit::tools` gives them as `dyn Tool`).

API changes other repositories must follow:

- `ExecBackend` gains `shell`, `platform`, `limits`, `read_within`,
  `write`, `peek`, `glance`, `take_ended`, `watch` and `heard`, each with a
  default;
  `Command.env` and `Command.input`; `Confinement.read_only`; `Ran::Running`
  gains `terminal` and `waiting`; `Progress`, `Ended` and `Process` gain
  fields; `shell_kit` is deprecated (`ShellKit::builder`); `wait_seconds` 0
  is the background.
- `harness_loop::Config.shell`, `Input::Notice(Event)`.
- `Host::{processes, stop_process, interrupt_process, read_process,
  type_to_process}`, `ProcessRow`, `TYPED_MAX`, `Update::Output`,
  `Target::ProcessInput`, `MemoryHostBuilder::exec`.

## 2026-12-27 — Permissions: deny rules, bound approval tokens, a command floor and framed outside content [nm]

The permissions package (`docs/permissions.md`). Deny rules from the
preset (`[policy] deny`) and from `Grants::deny` refuse before anything
is asked (`policy.denied`, `policy.unreadable`). **Approval tokens are
now also bound to what was shown and expire**: a token carries the
digest of the card the person saw and lasts two minutes (a capture
token ten seconds); main already made them single use. A person's
reason for a denial reaches the model. The command floor refuses five
kinds of command at every level (`shell.forbidden`); writes to shell
start-up files and secrets folders are refused; the confinement's never
list holds them, and results say how far the backend enforced it and
what it refused. Secrets in outside content are withheld before the log
and the model see them; outside content reaches the model framed when
the session's `session.start` says `outside_frame`; text that reads
like instructions is named on later outward approvals. Interceptors
answer allow, ask or deny, and a panic is a denial. A session nobody
can answer denies every ask (`policy.unattended`); a turn with many
refusals stops (`policy.breaker`). Activity gets the permission
records of `harness_host::AUDIT_KINDS`, details by name and count only.

**Schema revision 4** (`docs/schema.md`): scope kinds `screen`, `app`,
`store`; privacy tags `contains_screen`, `contains_transcript`;
`outside_frame` and `policy` on `session.start`. Every recorded fixture
replays byte for byte.

API changes other repositories must follow:

- `ScopeResolver::verify_action` with `Target::Shown { approval, digest }`
  and `Target::Rewind { before }` (`user_actions::contract::run_tokens`
  is the suite); `MemoryScopes::new(clock)`; `MemoryHost::action_token`.
- `Host::decide_approval_with(.., reason, ..)`: a reason over 16,384
  bytes is `InvalidInput("reason")`.
- `Grants::{denies, switch}` (and `deny`); `HostConfig.deny`.
- `ExecBackend::{enforcement, refused}`, with defaults.
- `harness_loop::Link::Ask` from `pre_tool`.
- `HostConfig.start_fields`: a host writes `outside_frame` and `policy`
  on new sessions only when it is set (the engine sets it; the rerun of
  a recorded fixture follows the fixture).

Deviations: tokens extend main's `user_actions::Target` (no separate
token book); `MemoryHost::user_action` is kept, not deprecated, and
mints a bound token. Main's capture judge and its order of checks are
kept. Meta `enforcement` is left out for a backend that enforces
nothing, so recorded fixtures keep their bytes. An interceptor's denial
keeps outcome `denied`, with code `interceptor.denied`. The line that
tells the model nobody can answer is added only when `outside_frame` is
on. The session's `policy.autonomy` is a word, not an enum.
`StartPolicy` is new in harness-core. Open: the request context has no
screen, instructions or transcript tail yet, so T-PRM-02-2, 02-3, 22-3
(fixture rows) and 24-2 are owed with the fixture `permissions`, which
is not built; T-PRM-27-3 is covered in the loop, not the host.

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

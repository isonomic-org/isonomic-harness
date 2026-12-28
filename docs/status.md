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
and `status-2026-12-27-tools.md` (the tools and permissions entries of
27 December).


## 2026-12-28: memory (package 08)

Built: the memory scope kind and card; the block as plain lines; the
person's memory page calls; session search, `session_search` and
`search_sessions`; export; the title guard; instruction files with the
person's mark and write protection; the skill repeat stub.

Deviations:

- Block lines carry no id or age (MEM-07.5); a context record is still
  written every turn, so "no event" reads as "no record lists it".
- `StoreError` has no invalid-input kind: a bad search cursor is
  `Backend("invalid input: ...")`.
- `sessions.slow` is not wired (no clock limit in the host's past
  search); head-and-tail results set no untrusted meta.
- The marks store is set with `Host::set_notes_trust` (no `Deps` field);
  the per-session nested limit counts since the last summary; the
  "more notes exist deeper" line is not written.
- The token target is `Target::TrustNotes` (the plan's `ActionKind`).
- The loop tests of instruction files drive the loop directly; the
  fixtures `notes-change` and `notes-nested` are not recorded.
- Not built: `send_with` with skill blocks (MEM-39) and its tests.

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

## 2026-12-28 — Memory: saves on the person's quote, shelves with limits, the person's pause [nm]

Schema revision 9: `session.start` carries `memory_off`, a context
record carries `instructions` and `system.memory_layout`, and a `user`
event can hold a `skill` block. The memory tools take the plan's inputs
(`text`, `quote`, `scope`, `replaces`; `memory_forget` takes `id`) and
answer `Saved m_7 (user). 12 of 64 kept.`, `Revised`, `Already kept as`,
`Forgot`; search lines end in a reference. Shelves hold 64 entries and
8,192 bytes (notes 32 and 4,096); a full shelf lists the five least
used. Entries are one line of at most 400 bytes; 8 revisions are kept;
ids are `m_N`. Never-store gains hidden orders and runs on the quote too.
An agent's note written under untrusted content is stored tainted and
never placed. Three failed saves in a turn give `memory.try_later`. The
person's pause stops an open session at its next call and turn.

Deviations: the memory tools keep the `ReadsPrivateData` effect and no
scope (no `ScopeKind::Memory`); the loop's memory check stays the ask
path, and an agent's note no longer asks. The quote must still share a
word with the text, as before. The approval card shows the call's input,
not the plan's four preview items. The block keeps the earlier
`<user_notes>` frame in requests: the plan's block text
(`harness_core::memory::block_text`) is in core and chooses what is
placed, but the log's fill is not changed yet. Not built yet: session
search, titles' word guard, export, instruction files, the skill block,
the `memories_*` host calls, `[memory]` preset fields.

API changes other repositories must follow:

- `MemoryStore::used` is `touch(ids, now)`; `find` and `delete_all` have
  defaults. `MemoryResolver` gains `switches` and `pause` with defaults.
  `Memory` gains `used` and `tainted`, `Write` gains `tainted`.
- `MAX_CHARS`, `MAX_PER_SCOPE`, `errors::SCOPE_FULL` and
  `block::{Budget, place, refs, FRAME_TOKENS}` are gone; `block::budget`
  gives tokens and `block::build` the block.
- `harness_policy::memory::check_evidence` takes the person's messages
  (`harness_memory::evidence::said`), `check_never_store` the write, and
  `asks` the change. `never_store::Category` names are the plan's.

## 2026-12-27 — Web and browser: site lists, cached parts, saved files, dialogs, takeover, change reports [nm]

The second web and browser round (`docs/kits-web.md`,
`docs/kits-browser.md`). Addresses are read over https when written
without it; presets and the person refuse or allow sites; a read the
person allowed stays on its site; parts and `find` come from a page
cache; crawler rules follow who chose the address, across a reload;
searches take a recency word; `save_url` saves a file into a linked
folder. Pages report what changed after an action, hold dialogs until
the model answers, name a foreign frame's site (which is its own
approval), show the console, refuse downloads and hand-offs, and say
what a call is doing while it runs. The person can take over a page to
sign in and hand it back; a page of a site they signed in to reads
private data. Older views of a page are trimmed first in compaction.

**Schema revision 8**: the event `browser.person_control` and the live
delta kind `activity` (`docs/schema-revisions.md`). Fixtures `web-chosen`,
`browser-control` and `browser-views` are new; `kits-web` and
`kits-browser` change (`fixtures/CHANGES.json`). Deviations:
`docs/kits-deviations-web.md`. Host calls: `docs/host-api-web.md`.

API changes other repositories must follow:

- `Page` gains `cut`, `redirects`, `needs_scripts`; `SearchHit` gains
  `published`; `Egress::read_with`, `save`, `saves` and
  `SearchProvider::search_recent` are what the tools call.
- `Action::ALL` has 11 actions; `Surface` gains `text`, `console`,
  `sites`, `hold`, `release`, `held`, `show`, and `View.text` must be
  written by `browser::text::render` from decoded nodes.
- The suites return `Ran`; the engine calls `assert_complete` naming
  every skipped row.
- `Access.adds` and `ToolCtx.approved` are new fields; every struct
  literal sets them (`Vec::new()`, `false`).
- `http://` and bare hosts are upgraded to https, not refused; the
  result cap of web and page results is 4,096 bytes at most.
- `Host::browser_take_over`, `browser_hand_back`, `browser_show`,
  `browser_pages`, `set_web_deny`, `BrowserPage`, `WebDeps.deny`,
  `Target::BrowserTakeOver`, `BrowserShow`, `WebDeny`; the engine calls
  `browser_hand_back(.., None)` when a hold ends by itself.
- `harness_compact::older_page_views`, `PAGE_HEAD_BYTES`;
  `TrimCandidate` gains `head_bytes` and `tail_bytes`.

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

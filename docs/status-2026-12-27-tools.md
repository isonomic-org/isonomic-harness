# Status: 27 December, tools, permissions and fixes

Moved from `status.md` unchanged. Newest first.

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

# Tool kits: the frame

Per "Tool kits: architecture v0.3". This page covers what every kit shares;
each kit adds its own section when it ships. Differences from the
references are in `kits-deviations.md`.

## Pieces

| Piece | Where |
| --- | --- |
| `Effect::ModifiesData`, `ApprovalRule::Grant`, `ScopeKind`, `Remember` | harness-core `kinds` |
| `Scope`, `PreviewItem`, `Access`, `GrantAnswer`, `HeldGrant`, `grant_effect` | harness-core `access` |
| The offer table (`offer`), `admit`, `KITS`, `KitMember` | harness-core `offer` |
| The verdict (`Policy::judge`, `Resolved`) and `rememberable` | harness-policy |
| `Tool::kit`, `Tool::access`, `ToolCtx::result_cap`, `ToolDone::meta` | harness-tools |
| The resolving state (`Output::Resolve`, `Input::Resolved`) | harness-loop `resolve` |
| `Grants`, `MemoryGrants`, `Standing`, `grants::contract` | harness-toolkit |
| `[kits] use` | harness-preset |
| Offer filters, resolve, recheck, remember, folders, forget | harness-host `kits` |
| The shell specs and codes (`shell`); `ExecBackend`, `Confinement`, `ScriptedExec`, `shell::contract`, the danger mark | harness-core; harness-toolkit `shell` |

## Offering

A kit tool is a tool whose spec has a `scope` and whose `kit()` names one
of `files`, `shell`, `web`, `browser`, `computer`. It is never offered by
`tools.allow`. A new interactive session is offered the preset's kits'
tools that pass three filters:

1. **Capability.** The offer table, by profile and model:

   | Profile | Display tools | Kit tools | Result cap |
   | --- | --- | --- | --- |
   | high | 5 | 20 | 16 KiB |
   | standard | 5 | 12 | 8 KiB |
   | intel | 5 | 4 | 2 KiB |
   | low, unknown, none | 0 | 0 | none |

   The smallest local model, and a model whose caps say it cannot call
   tools, get nothing. These are starting values, to be measured on the
   Intel machine.
2. **Grants.** A tool passes only when the app holds a grant (standing, or
   remembered for this session) for its act on its scope kind. No grant,
   no tool.
3. **Budget.** Core tools first, kit by kit in the preset's order, then the
   rest in the same order, up to the table's count.

A kit tool named in a preset's `tools.allow` is not offered that way: it
still has to pass the three filters. The context record lists the linked
folders' names when a folder tool is offered, and the model's context text
says "Linked folders: …", so the model need not spend a call to learn them.

The offer table's count is followed by byte admission per profile: a
kit tool that does not fit is findable through `find_tool` and named in
the system text's last line (`docs/tools.md`). The `connectors` kit's
tools have no scope; see `docs/tools.md` for their listing, routing and
the connector gate.

## A call

1. The loop puts the call in the **resolving** state and asks the host.
2. The host runs the tool's `access`: what it will touch, a preview,
   whether it can be undone, the longest remember, whether it is confined.
   A failure, a missing access, or a scope of the wrong kind is the call's
   result (`kit.no_access`, `kit.scope`, or the tool's own code), never an
   approval.
3. The host checks the grants for the act (`grant_effect`): allow, ask, or
   deny with a reason. An access may name other scopes (`also`), any one
   of which covers the call; the call is judged on the first a grant
   allows, else the first that asks, else the access's own scope.
4. Policy judges the call on its effects (narrowed only by a confined
   access, never widened), the session's flags and the grant answer, in
   this order: cell, grant denied, three-flag rule, strict autonomy,
   unconfined code, outward action, unconfined change to data that is not
   both granted and reversible, else allow.
5. An ask emits `approval.request` with the scope, preview, `reversible`
   and `remember`: `once` for the three-flag rule, code, autonomy, an
   irreversible act or no access; otherwise the access's.
6. At run the host checks the grants again. A grant revoked since the
   verdict refuses the call (`grant.revoked`). Only a denial refuses: a
   grant switched to "ask first" after the verdict does not ask again,
   because the verdict already allowed the call or the person answered it.

## Remembering

`decide_approval` takes an optional `remember`. With a verified
user-action token and an allow, the host holds it to the request's
`remember` and, once the loop has taken the decision, calls
`Grants::remember`. `session` covers the same tool acting the same way on
the same folder or site, in that session only (a fork has its own id): the
grants keep the answer for the act and the place, and the host keeps which
tool it was for, so another tool on the same place asks again (`allows`).
`always` issues a standing grant without "ask first", `once` changes
nothing. A session approval answers a standing grant's "ask first" and
never outlives it: once the grant is revoked, the approval allows nothing
(part of the grants contract), and revoking clears the approvals based on
it, so issuing the grant again asks again (`grants::revoking`). Purge
forgets the purged sessions' approvals.

## The files kit

Eight tools over the host's `FileSystem` (`FilesKit` in `Deps.kits`; `MemoryFs` is the
fake), specified in `harness_core::kits::FILES_SPECS`: `list_dir`,
`read_file` and `search_files` (core, parallel, reads), then `write_file`,
`edit_file`, `move_path`, `trash_path` and `undo_change` (serial,
`modifies_data`). Paths are logical: a linked folder's label, then the
path inside it. Errors are
the `files.*` codes in `harness_core::kits::files_errors`.

- **Resolving.** `access` resolves every path once, refuses what is not
  plainly inside a linked folder, read-only folders for changes, and
  protected names, and keeps the places for that session's call. The
  approval preview shows whole values: the path, the text of a write, the
  find and replace of an edit.
- **The service checks again.** A `Place` names the app. Whatever a caller
  puts in one, the service refuses a folder that is not linked for that
  app now, a change in a folder linked for reading only now, a link that
  leads out, and a protected place. Changes are tied to their call and can
  be undone (`FileSystem::undo`), where the service says so for each
  place the change touches (`reversible_at`, the folder's answer by
  default), asked once at access and handed to the change itself
  (`write_with`, `rename_with`, `trash_with`: kept or not, as that
  call's approval said); an undo waits, with
  `files.changed_since`, for a later change on the same places to be
  undone first, and refuses, with `files.undo_conflict`, while a place
  it would put back holds anything but what the change left there
  (changed outside the engine since), or a folder above one is no longer
  a folder. Once the person confirms, `undo_with(.., overwrite: true)`
  puts the places back over such a change (what is there now goes to the
  Trash, never away; a removed folder above what comes back is made
  again) and notes that it overwrote, with what it moved. It checks
  every place first and changes nothing if one fails; every other
  refusal stays, a folder above that is now a file included. A purge drops what was kept for the
  undo of the purged sessions' changes (`FileSystem::forget`): a kept
  file's content is the person's data. `files::contract` is the suite;
  the engine's service runs it too.
- **`undo_change`** lets the person undo a change by asking in the chat.
  Its one field, `path`, names a changed file or folder; empty means the
  latest change. `access` picks the change once, from
  `FileSystem::changes` (this session's changes that are not undone,
  newest first; the tool asks for 32): the latest at, under or above
  `path`, or the latest of all. The call undoes exactly that change
  (`FileSystem::undo`), after checking it is still undoable (another
  undo may have taken it since; then it says so, and undoes nothing).
  Only this session's changes are found, never another session's or
  app's, so a fork does not find its parent's. The approval names the change's folder, shows
  "Undo" (like "Edit of Design/notes.md", "Move of A to B", "Move of A
  to the Trash") and "Restores" for each path ("as it was before", or
  "removed (it did not exist)"), and is not reversible (there is no
  redo): it asks even under a standing allow, and only once. Refused at
  access, without asking: `files.nothing_to_undo` (no such change; the
  message names up to ten paths this chat can undo), `files.changed_since`
  (a later change, by any session, touched its places),
  `files.not_undoable` (made with nothing kept), `files.undo_conflict`
  (its places were changed outside the engine since, or a folder above
  one is no longer a folder), and the read-only,
  not-linked and protected checks of the folder as it is linked now. The
  result reads like "Undid the edit of Design/notes.md; it is as it was
  before." Offered with the other changes, last: on the smallest tool
  budget it is the first to go.
- **Lines.** A line longer than 512 bytes is shown as several display
  lines, and every line number counts display lines: `read_file`'s header
  and `from_line`, `search_files` hits and `edit_file` results agree.
- **Results fit the cap** (at least 1 KiB): listings and searches page
  with `after`, reads with `from_line`, and pages cover the content
  with no gap or overlap. A search's `after` is how many results were
  already shown; its closing line counts the rest and names the value.
- **`edit_file`** finds its place with the match ladder (`files::ladder`):
  exact text, then whole lines ignoring trailing spaces, then ignoring
  spaces at both ends, then with typographic punctuation folded. Each step
  must find exactly one place. The result says which step matched and
  shows the changed lines. Line endings and a byte order mark are kept.
  It writes with the text it read as `FileSystem::write`'s `expect`: when
  the file no longer holds it, nothing is written and the result is
  `files.changed`, telling the model to read the file again. `write_file`
  gives none; it sets the whole text, or adds to the end, by itself.
  (`files.changed` is about a file and the caller's read of it;
  `files.changed_since` is about an undo and a later change.)
- **Result meta** (for the person's view, never the model): `scope` (the
  folder's id), `backend` (`host`), `path`, `to` for a move, and
  `pre_image` (the call id) for a change that was made and can be undone;
  for `undo_change`, `undid` (the undone change's call id) and no
  `pre_image`.
  The service keeps changes by session and call.

Differences from the references are in `docs/kits-deviations.md`.

## The web and browser kits

`read_url` and `web_search` over `Egress` and a `SearchProvider`, and four
page tools over a `Surface`: `kits-web.md`. One rule of the frame changes
with them: an approval for an action on a site may be remembered for the
session although the action cannot be undone.

## The shell kit

Four tools over the host's `ExecBackend`: `run_command`, `process_read`,
`process_stop` and `process_write`, which types into a running command.
Every command and every write asks on the person's machine and offers
"once" only; a password prompt is left to the person. Processes have
limits, end with their session, and become a notice in the log when they
end unread. The person lists, stops, reads and types into them through
the host, and sees their output live. All of it is in `kits-shell.md`.

## Tests

- The verdict table row by row at each autonomy level, and every existing
  tool's verdict unchanged (harness-policy `verdict_tests`).
- The grants contract, passed by the fake (harness-toolkit `grants`).
- The offer table and admission (harness-core `offer_tests`), and the
  kits-offer fixture.
- The host flows with fake kit tools (harness-host `tests/kits.rs`).
- A snapshot of every spec (harness-core `tests/specs.rs`).
- The files contract, passed by the memory store (harness-toolkit
  `files::contract`); the tools over it (`tests/files.rs`); invariant 9
  over generated inputs (`tests/files_caps.rs`); an edit racing another
  write (`tests/files_race.rs`); the parity vectors of R1
  and R2 (`tests/parity/`); the two files fixtures replayed through the tools
  (`tests/files_fixture.rs`); and the kit through the host (harness-host
  `tests/files_kit.rs`).
- The exec contract, passed by the scripted backend, and shown to fail
  for a backend without the process limit (harness-toolkit
  `shell::contract`); the tools over it (`tests/shell.rs`); a stop at any
  moment over generated sequences (`tests/shell_stop.rs`); the danger
  mark's pattern rows (`tests/shell_danger.rs`); the kits-shell fixture
  replayed through the tools (`tests/shell_fixture.rs`); and the kit
  through the host (harness-host `tests/shell_kit.rs`).

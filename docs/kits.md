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
| The `agents` kit: `delegate_task` (`AGENTS_SPECS`, scope kind `session`, no grant), `Helpers`, `child_tools`, `FakeHelpers` (`docs/agents.md`) | harness-core `kits::agents`; harness-toolkit `agents` |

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

Eight tools over the host's `FileSystem`: `list_dir`, `read_file` and
`search_files` (core, parallel, reads), then `write_file`, `edit_file`,
`move_path`, `trash_path` and `undo_change` (serial, `modifies_data`).
Paths are logical: a linked folder's label, then the path inside it.
`access` resolves every path once, refuses what is not plainly inside a
linked folder, read-only folders for changes and protected names, and
keeps the places for that session's call; the approval preview shows
whole values. Specs, result texts, codes, the guard, the wildcard and
pattern subsets, documents, attachments and the two suites are in
`kits-files.md`.

## The web and browser kits

`read_url`, `web_search` and `save_url` over `Egress` and a
`SearchProvider`: `kits-web.md`; four page tools over a `Surface`:
`kits-browser.md`. One rule of the frame changes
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

## The media and documents kits

`image_read` (`media`) reads a picture's size and text, and sends the
picture to a model that can see; `present_files`, `artifact_write` and
`doc_convert` (`documents`) hand over finished files, keep documents
beside the chat and convert documents into new files. `notify` is a
session tool. Two tools that declare no effect, `artifact_write` and
`notify`, still change what the person sees: plan mode refuses them and
helpers never get them (`QUIET_CHANGES`). All of it, with notices,
feedback and read aloud, is in `kits-documents.md`.

## The speech kit

`audio_transcribe` turns an audio file in a linked folder into text with
times, a page of at most 900 seconds at a time; `speak` says text aloud
on the computer's speakers. Neither can start a capture. With the
host's read aloud and the voice an app chooses, all of it is in
`kits-speech.md`.

## The computer kit

The `computer` kit reads windows as lines, pictures them, and clicks and
types in other apps (`harness_senses::screen` over the engine's
`Desktop`). Every action asks, at every level; reading marks the session
private and outside. All of it is in `kits-computer.md`.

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

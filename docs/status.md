# Status

Newest first. Every deviation from the Milestone 0 brief is stated here.
Entries for the Milestone 0 crates (step 0 through harness-host) are in
`status-milestone-0.md`; later entries are in `status-2026-11-15.md` (15
November and before) and `status-2026-11-16.md`.

## What is left, in priority order

This list drives the next job. "Design" is "Tool kits: architecture v0.3",
which is not in this repository: a worker needs its text for those rows.
"Review" is `docs/architecture.md` on the branch `docs/architecture-review`
(not merged). [nm] marks a change that needs the needs-master label.

1. **`skill_save`** (#51, second pull request; design) [nm]. Always asks,
   offers only "once", the saved skill is not listed afterwards; the
   refused-save row of the skills-basic fixture. Blocks the SDK, the
   skills repository and Chat's skill rows.
2. **Review phase 1, the rest** (no schema change): S2 (a client tool's
   result from an app that is not first-party, and a personal skill's
   text, count as untrusted); S3 and item 5 (purge also clears the audit,
   the app meters and the files kit's pre-images; `FileSystem::forget`);
   R7 (a step id on `Input::Model` and `Input::ModelError`); R6 (keep each
   summary beside the "not shown" note); the small ones in item 8 (S6,
   S7, R9, R13, S8).
3. **State that survives a restart** (review phase 2): a `PresetStore`
   trait so a session never falls back to `chat` (R2); the limits and the
   catalog text in `session.start`, the meter rebuilt from the log (R3,
   C3) [nm]; `get_meta` and a paged `list_meta` (P3, R14).
4. **Shell kit** (#52; design) [nm]: `ExecBackend`, three tools, the
   kits-shell fixture.
5. **Web and browser kits, the search provider** (#53; design) [nm].
6. **The component catalog in the system text** (#69) [nm]: open question
   in the issue on how the text reaches the harness.
7. **Cost per step** (review phase 3): planning without cloning the log
   (P2), incremental indexes and history (P1), a better token estimate
   (C1), a stable prefix (C2).
8. **Files kit follow-ups** (#63 to #66): the rest of a search, an edit
   racing a write, undo out of order.
9. **Agents as principals with their own grants** (`docs/requests.md`,
   from isonomic-id): open, not started.
10. **Coupling** (review phase 4): a specs crate out of harness-core [nm],
    one `Kit` trait, a `MemoryHost` builder.
11. **Memory** (#15 to #20): out of version 1.
12. Milestone 0 gate items still open in `PROGRESS.md`: the schema freeze
    (9), and the report and smoke runs on the Intel Mac (12, 13).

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

## 2026-11-29 — Skills: the loader, the catalog and the tools

Per "Tool kits: architecture v0.3", "Isonomic Skills" (`docs/skills.md`).
Deviations 26 to 44 in `docs/kits-deviations-skills.md`. `skill_save` is
the next pull request; schema revision 1 stands. After review: a name is
`a` to `z`, digits and hyphens only; the three root names are not skill
names; the tools check file names themselves.

Owner decisions, 29 November: the skill store interface stands as built
(`enabled`, `skill`, `files`, `read`, `used`), and a personal skill hides
a bundled skill of the same name.

- **harness-core**: `skills` (the two tool specs, the name rule, the
  section id) and the skill budget in `offer`. No schema change.
- **harness-skills** (new, no I/O): the header reader, the catalog,
  `SkillStore` with `MemorySkills` and its contract, `SkillKit`.
- **harness-preset**: `[skills] use, save`; the section id `skills` is kept.
  No built-in preset changes.
- **harness-loop**: `Config.skills`, the prompt's last section.
- **harness-host** (API change): `Deps.skills`;
  `MemoryHost::with_services`.
- **harness-testkit**: the skills-basic fixture.
- `THIRD-PARTY-NOTICES.md` carries R1's skills port and R16's notice.

## 2026-11-29 — Ask widgets

The model can ask through a component: `ask_form`, `ask_decisions`,
`ask_time_slot`, `ask_period` and `ask_amount`, per "Ask widgets: spec v1"
(`docs/ask.md`). Requested by Chat (#57).

- **harness-core** (contract, needs-master; no schema change, still
  revision 1): `ask::{AskSpec, ASK_SPECS, ask_spec, ask_tool_spec,
  validate, validate_answer}`; the input and answer schemas as files in
  `crates/harness-core/schema/ask/`. No event type, tool kind or field was
  added, so every existing fixture is unchanged byte for byte.
- **harness-preset**: `[ask] tools, enabled`; an unknown name is an error,
  more than 4 is an error in an interactive preset. `Preset::ask_tools`.
  chat is version 8: it lists four ask tools and sets
  `policy.client_timeout_ms = 600000`.
- **harness-loop**: an ask call is validated before it reaches the app:
  the reason on the first failure for a tool in a turn, then `Ask in words
  instead.` (`ask.invalid`). `Config::offer_asks` keeps the app's ask
  tools the preset lists, under the display gate; `Config::asks`,
  `Config::set_tools`. The client-tool lifecycle is unchanged.
- **harness-testkit**: the asks fixture.
- After review: a client tool registered under a known ask name is
  offered and run as `ask_tool_spec` gives it; `ask_decisions` refuses a
  repeated id; `ask_period` refuses a date that is not a real YYYY-MM-DD
  date; enum numbers compare by value.
- Owner decisions, 29 November: the answers of `ask_time_slot`,
  `ask_period` and `ask_amount` hold the typed answer or the plain card's
  `text`, never neither or both; `booked` is `booked_minutes`; ranges out
  of order and a `step` of zero or below are refused.
- Deviations and choices: `ask_tool_spec` takes `&AskSpec`, as #57 asks,
  not a name as the spec's 3.1 has it. The spec gives only `ask_form`'s
  schema in full; the other four are written from its prose (7.3 to 7.5),
  and every name and bound chosen is listed in the pull request. The
  fixture also records `moved_on` and an unreadable answer, which #57
  lists and the spec's 9.1 does not.

## 2026-11-28 — Tool kits: the files kit

The first kit, per "Tool kits: architecture v0.3" (`docs/kits.md`).
Deviations 1 to 25 under "The files kit" in `docs/kits-deviations.md`.

- **harness-core**: `kits` (the seven specs, `kit_spec`, the `files.*`
  error codes). No schema change.
- **harness-toolkit**: `files`: the `FileSystem` trait and its contract
  suite, the path resolver, the match ladder and line model ported from R1
  with parity vectors from R1 and R2, `MemoryFs` (links, read-only folders, links on
  disk, pre-images and undo), and `files_kit`. Dev-depends on
  harness-testkit for the fixture replay.
- **harness-host** (API change): `Deps.files`; a host given one registers
  the kit. `MemoryHost::with_files`.
- **harness-preset**: chat is version 7 and uses the files kit.
- **harness-testkit**: the kits-files-read and kits-files-write fixtures.
- `THIRD-PARTY-NOTICES.md` carries the notices of R1 and R2.

## 2026-11-28 — Tool kits: the frame

The shared frame every tool kit runs on, per "Tool kits: architecture
v0.3" (`docs/kits.md`); no kit ships yet. Deviations are in
`docs/kits-deviations.md`.

- **harness-core** (schema, additive, still revision 1): `modifies_data`,
  rule `grant`; `scope?` on tool specs; `scope?`, `preview?`,
  `reversible?`, `remember?` on `approval.request`; `remember?` on
  `approval.decision`; `meta?` on `tool.result`; `folders?` on the context
  record. `access` and `offer` modules; `display_capable` wraps the offer
  table. The revision stays 1, so every existing fixture replays byte for
  byte, header included.
- **harness-policy**: `Policy::judge` with an optional resolved access and
  grant answer; `evaluate` is `judge` with none, so every existing tool
  gets the verdict it got. `rememberable`.
- **harness-tools / harness-loop**: `Tool::kit`, `Tool::access`; the
  resolving state between waiting and the verdict.
- **harness-toolkit**: the `Grants` trait, `MemoryGrants`, the contract.
- **harness-preset**: `[kits] use`; an unknown kit fails at `kits.use[i]`.
  The test preset names `files`.
- **harness-host** (API change): `Deps.grants`; `decide_approval` takes
  `remember: Option<Remember>` before the token; the offer filters, resolve,
  the recheck at run, remember on decide, folders, forget on purge.
- **harness-testkit**: the kits-offer fixture and fake kit specs.
## 2026-11-28 — No display tools for a model that does not call tools

- **harness-loop**: `Config::calls_tools` (true by default) and
  `with_tool_calls`; `offer_display` offers none when it is false.
- **harness-host**: `model_config` sets it from `ModelCaps::tools`, so an
  engine whose smallest model cannot call tools reports `tools: false` for
  it and that model is offered no display tools on any profile.
  `ScriptedModel::without_tools` for tests. No schema change.

## 2026-11-28 — A display call is the host's to answer

- **harness-host**: `client_tool_result` for a display call is `NotFound`
  (an app renders display calls and never answers them; the wire answers
  `not_found`). Before, it was dropped as a late result. No schema change.

## 2026-11-28 — Display widgets (revision 1)

The model can show a component inline: `show_table`, `show_steps`,
`show_metrics` and `show_chart`, per "Display widgets: spec v1"
(`docs/display.md`).

- **harness-core** (schema revision 0 to 1, additive): `ToolKind::Display`;
  optional `display` on `tool.result` (`shown`, `retry`, `fallback`), absent
  on every other call; `display::{DisplaySpec, DISPLAY_SPECS, display_spec,
  display_tool_spec, validate, display_capable}`; the schemas as files in
  `crates/harness-core/schema/display/`. Logs without display calls keep
  every event line byte for byte; only the header's `revision` reads 1.
- **No new dependency.** harness-core keeps serde alone: a small strict
  reader turns the shipped schema text into `Value` (`display/json.rs`),
  and the validator covers the subset the spec names.
- **harness-preset:** `[display] tools, enabled`. The built-in `chat`
  preset is version 6 (the spec said 4; 5 had shipped since) and offers the
  four starters. An unknown name is an error, more than five entries in an
  interactive preset is an error, and a duplicate warns.
- **harness-loop:** `Config::offer_display` puts the display tools after
  the others when the preset enables them and `display_capable(profile,
  model)` holds; it runs again when the model is picked and when client
  tools change. A display call never asks, never reaches the host, and
  records no duration. One retry per widget per turn, counted from the
  turn's events, so a resumed session counts the same.
- **Fixture `display`.** Two tests that measure the context window now use
  the chat preset without display tools: the four schemas add about 700
  tokens to each request on a capable model.
- **Downstream:** `ToolResult` gains a field, so code that builds one with
  a struct literal adds `display: None`.

## 2026-11-27 — Tools offered only where they can work

A tool can now decline a new session with `Tool::offered(app)`, true by
default; the host leaves a declined tool out of that session's registry
and out of the specs the model sees. The connection tools forward to a new
`Connections::offered(owner)`, also true by default, so an engine whose
owner has nothing connected no longer hands the model `connections`,
`connection_read` and `connection_act`. That also drops the preset's tools
prompt for such a session. Found on the Mac: with the three tools offered
and nothing connected, a 2B local model answered "plan one day in Lisbon"
by saying it had no travel planner connected. A session keeps the tools it
started with; one started after a connection is added gets them.

## 2026-11-27 — Connected-app tools in the toolkit

Replaces the entry of the same day that had the chat preset allow
`app_read` and `app_act`, tools the engine would have built itself. The
plan puts connected-app tools in harness-toolkit over the
`services::Connections` trait, so the toolkit now ships them:

- `connections` lists the owner's connections, by handle and label, with
  each operation's name, description, input schema and whether it only
  reads. Effect: reads private data.
- `connection_read` runs an operation that only reads. Effects: reads
  private data, ingests untrusted content. Policy lets it run, until the
  three-flag rule applies.
- `connection_act` runs any other operation. Effects as above plus acts
  outward, so a supervised session asks the person every time.
- Each call names a connection the owner holds and an operation it offers;
  an operation marked read-only must go through `connection_read` and any
  other through `connection_act`, else a readable `connection.denied`.
  Results over 16,000 characters are cut short.
- `services::Connections` gains `operations(owner, handle)`, a default
  method answering none, and the `Operation` type. Existing implementations
  keep compiling. `connected(service)` gives the three tools to register.
- The chat preset is version 5: it allows the three tools instead of
  `app_read` and `app_act`, and its tools paragraph names them.

No change to the event schema, the preset file format or the host API.


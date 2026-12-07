# Status

Newest first. Every deviation from the Milestone 0 brief is stated here.
Entries for the Milestone 0 crates (step 0 through harness-host) are in
`status-milestone-0.md`; later entries are in `status-2026-11-15.md` (15
November and before), `status-2026-11-16.md`, `status-2026-11-28.md`
(27 to 29 November) and `status-2026-12-06.md` (6 December).

## What is left, in priority order

This list drives the next job. "Design" is "Tool kits: architecture v0.3",
which is not in this repository: a worker needs its text for those rows.
"Review" is `docs/architecture.md` on the branch `docs/architecture-review`
(not merged). [nm] marks a change that needs the needs-master label.

1. **State that survives a restart, what is left** (the entry below
   has what is done): the catalog text in `session.start` [nm]. A purge
   leaves the app's presets in the preset store, as it left them in
   memory: whether it should delete them is open. `list_sessions` still
   reads all of an owner's rows, a page at a time, to order them by
   last change; ordering and filtering in the store is not built.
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

## 2026-12-07 — State that survives a restart

Three things a restarted host used to lose or read whole. The event
schema gains one optional field [nm]; the host API gains a required
dependency and an error [nm]. The preset format is as it was.

- **Presets** (harness-host, new module `presets`): an app's presets
  are kept in a `PresetStore` (`Deps.presets`; `MemoryPresets` is the
  in-memory one), every version, valid or not. `put_preset` writes the
  store first. The host reads the store once, before its first call
  that needs a preset, and checks each text against the ceiling it has
  now. A stored session loads on the version it was created from; a
  built-in whose version moved on runs on the built-in of the same
  name. Before, an app's presets were gone after a restart and its
  sessions ran on `chat`. Now a session whose preset is not kept does
  not load (`HostError::PresetMissing`), and never runs on another.
- **Limits** (harness-core, harness-host): the limits a session is
  created with (`CreateOptions.limits`) are recorded as `limits` on
  `session.start` and read from the log when the session loads. Before,
  a restarted host ran the session on its preset's limits alone. A fork
  carries its parent's. Schema revision 1 stands: a session without
  limits of its own writes no field, and every fixture is unchanged
  byte for byte (`docs/schema.md`, "Limits on `session.start`").
- **Registry rows** (harness-log): `SessionStore::get_meta(session)`
  reads one row, and `list_meta(owner, after, limit)` answers a page in
  ascending order of session id. `all_meta` reads every page, 256 rows
  at a time, and refuses a store whose pages do not move on. The host
  loads a session and a fork's parent from one row; before, each load
  read the whole registry.
- Choices. The preset store is required, so no engine runs without
  saying where presets live. One version of a preset is written at a
  time: a second `put_preset` of the same preset meanwhile is refused
  with a `version` diagnostic. A preset that no longer fits a tightened
  ceiling runs no session (`InvalidPreset`) until the ceiling allows it
  again. Limits are recorded as the caller gave them, not as tightened
  by the preset.
- Tests: harness-log `tests/registry.rs`; harness-core `tests/schema.rs`;
  harness-host `tests/presets_restart.rs`, `tests/restart.rs`.

### API changes other repositories must follow

1. **`Deps.presets: Arc<dyn PresetStore>` is required.** For the engine:
   implement `put` (keep owner, id, version and text; never asked to
   write a version twice) and `list` (every record, any order), over
   storage that outlasts the process.
2. **`SessionStore::get_meta` is a required method, and `list_meta`
   takes `after` and `limit`.** For every `SessionStore`: rows in
   ascending order of session id, only those after `after`, at most
   `limit`; an empty page when there are no more.
3. **`HostError::PresetMissing(PresetRef)`** is a new variant. For
   isonomic-sdk: map it where host errors become wire errors.
4. **`SessionStart.limits`** is a new field (`StartLimits`, in
   harness-core). Code that builds a `SessionStart` names it; a reader
   of logs may ignore it.

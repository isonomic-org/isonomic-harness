# isonomic-harness: architecture review

- Repo: isonomic-harness, reviewed at `50b4041` (main, 2026-12-05)
- SDK checked against: isonomic-sdk `ff492ce` (read-only)
- Scope: every crate, xtask, CI; docs `spec.md`, `schema.md`, `host-api.md`,
  `kits.md`, `skills.md`, `status.md`
- Kind: review only; no code changed. Evidence is `path:line` at `50b4041`.

## 1. Summary

The harness is well made, and its main design holds up: an event log is the
truth, the loop is a pure state machine, and the host sits over engine traits
with no async runtime. The weak points are where the design meets scale and
restarts:

1. **Quadratic planning.** Every step rebuilds the request from the whole
   log, and compaction does it again per candidate: one `plan` takes 1.1 s
   at 400 turns (release, Linux); the Intel Mac will be slower.
2. **State outside the log.** Presets, session limits, meters and the skill
   catalog live only in memory, so a restart quietly changes a session.
3. **Reliability holes.** A fault can leave a half-open turn, a panic in a
   flush stops a session for good, a failed append fails silently.
4. **Security gaps.** Two ways around the three-flag rule; purge is
   incomplete.
5. **Wide core crate.** harness-core holds widget and kit specs, so most
   feature work touches the crate that needs owner sign-off.

The plan (section 4) fixes correctness first (all S), then performance, then
coupling.

## 2. Current architecture

### 2.1 Components

| Crate | Role | Depends on |
| --- | --- | --- |
| harness-core | Ids, `SessionEvent` schema v1 (revision 1), blocks, `Value`, runtime-free `BoxFuture`/`Stream`; also the ask, display, kits, skills, offer and access specs (~2,600 of ~5,000 lines) | serde |
| harness-log | `SessionStore` trait and `MemoryStore`, JSONL encode/decode with migrations (v0 to v1), `derive_history`/`request_for`, `ModelRequest`/`ModelEvent` | core, serde_json |
| harness-tools | `Tool` trait, scoped registry, input guard, batches, output limits, client-call lifecycle | core |
| harness-policy | Verdicts, three-flag tracker, approvals, budgets (`Meter`), autonomy | core |
| harness-preset | TOML presets, validation and ceilings; built-ins `chat` (v8), assistant-panel, test | core, policy, toml |
| harness-compact | Planning: trims, summaries, dropping turns against the window | core, log |
| harness-loop | `Session::handle`: input in, outputs out; turns, steps, tool dispatch, interceptors, context link, post-turn title | core, log, tools, policy, preset, compact |
| harness-toolkit | Standard tools, `services::*`, connected-app tools, files kit (`FileSystem`, resolver, `MemoryFs`), `Grants` | core, tools |
| harness-skills | Skill header reader, catalog and budget, `SkillStore`, skill tools | core, tools |
| harness-host | Registry, isolation, dispatch, enforcement, fan-out, watchdog, recovery, purge; engine traits; `MemoryHost` | all of the above |
| harness-testkit | Scripted model, fake tools, manual clock, recorded fixtures | core |
| xtask | `deps`, `fixtures`, `replay`, `report`, `smoke` | the only crate with I/O |

No library crate has I/O or names an async runtime (`xtask/src/deps.rs:19-53`).

### 2.2 Control flow of one turn

1. A host call (`send`) resolves the `Caller` and checks scope and ownership
   (`harness-host/src/sessions.rs:139-216`), then passes the input to `apply`.
2. `feed` runs `Session::handle` synchronously under the slot lock, inside
   `catch_unwind` (`host.rs:216-242`). The loop claims the inbox message and
   writes `turn.start`, `user`, an optional `system(context)` and
   `step.start` (`harness-loop/src/machine.rs:350-405`).
3. Each step checks budgets, runs `pre_step`, records `tools` if they
   changed, runs `harness_compact::plan` over the whole log, then rebuilds
   the request with `request_for` over the whole log and runs the `request`
   interceptors (`steps.rs:15-156`).
4. `flush` (`host.rs:300-353`) appends to the store, publishes to
   subscribers and starts a model-stream task (`host.rs:375-481`).
5. Stream chunks come back as `Input::Model`. Tool calls are batched, then
   go through guard, kit resolve and grant, and `Policy::evaluate`
   (three-flag, autonomy), giving allow, deny or ask. Engine tools run as
   executor tasks; client tools go through `ClientToolChannel` and return
   via `client_tool_result`. A decision needs a `UserActionToken` checked
   by `ScopeResolver`.
6. `turn.end` triggers post-turn steps (title), then the next inbox claim.

### 2.3 Data flow

- **Log.** Each session is an append-only `SessionEvent` sequence with no
  gaps; `SessionStore::append` refuses gaps
  (`harness-log/src/store.rs:72-99`). The registry is `SessionMeta` rows.
- **Request.** Every model request is a pure function of the log
  (`request_for`, `history.rs:68-121`), so `cargo xtask replay` can rebuild
  all 1,643 fixture requests byte for byte.
- **Compaction.** It writes a `compacted` event (trims, summary turns, the
  "not shown" note); the next `request_for` applies it.
- **Fan-out.** Bounded queue per subscriber; on overflow it rereads from
  the store, so no gaps. Deltas are lossy (`events.rs:419-612`).
- **Recovery.** `recover()` seals open turns as `interrupted`; a loop is
  rebuilt from its log on load (`admin.rs:180-200`).

### 2.4 Harness to SDK boundary

- **Pin.** The SDK depends on harness-core, harness-host and
  harness-toolkit over git, pinned to `d9511fb` (isonomic-sdk
  `Cargo.toml:29-36`). Harness main is one commit ahead (`50b4041`: overflow
  fixes, no type change).
- **Re-exports.** isonomic-proto re-exports harness-core as `schema` plus
  the event, block, spec, `display`, `ask` and `kits` items
  (`crates/proto/src/agents.rs:16-59`); call types are the SDK's own.
- **Handshake.** `Welcome.schema` carries `SCHEMA_VERSION` and
  `SCHEMA_REVISION`; the wire has its own `PROTOCOL_VERSION = 0`.
- **Tolerant decoding.** In harness-core (`Event::Unknown`,
  `Block::Unknown`, `Other(String)`); the SDK skips unreadable frames.
- **MemoryHost in tests.** The SDK testkit drives it via
  `MemoryHost::block_on` under a std mutex
  (`crates/testkit/src/agents.rs:80-85`); the agents conformance suite runs
  on MemoryHost and the engine.
- **Errors.** `HostError` to wire codes is mapped only in the SDK testkit
  (`agents_map.rs:12-45`); the engine keeps its own copy.

## 3. Problems found

Severity: **H** is wrong behaviour or a security gap; **M** is a cost or
latency problem, or a latent bug; **L** is hygiene. `[nm]` means the fix
touches the event schema and needs the needs-master label.

### 3.1 Reliability and correctness

| Id | Sev | Problem | Evidence |
| --- | --- | --- | --- |
| R1 | H | A fault arriving while messages are queued opens an orphan turn. `fail_now` → `stop_with` → `end_turn` → `claim()` writes `turn.start`, `user` and `step.start` before `mark_failed` clears the inbox. | `loop/src/stop.rs:22-31`, `machine.rs:527` |
| R2 | H | Presets live in memory only. After a restart an app-preset session (or a bumped built-in) quietly falls back to `chat`: new persona, tools and policy. | `host/src/admin.rs:77-113`, `sessions.rs:165-168` |
| R3 | H | `CreateOptions.limits` is not in the log and the host's meter starts at zero on load, so budgets loosen after a restart. | `sessions.rs:101,171,284-292` |
| R4 | H | A panic in `observe`, `persist` or a side effect leaves `slot.flushing = true` for good; the session never flushes again. | `host.rs:302` |
| R5 | H | A failed append sets the slot's internal `failed` flag and returns. No `session.status(failed)` reaches subscribers, the store may never get it, and a model stream already running is not cancelled, so it keeps costing tokens. | `host.rs:337-339`, `host.rs:217` |
| R6 | M | A later "not shown" note replaces a real summary: `history()` keeps the newest summary text but all summarised turns. Hit when a summary exceeds the 2,048-byte placeholder. | `log/src/history.rs:239-241`, `compact/src/lib.rs:276-305` |
| R7 | M | `Input::Model`/`ModelError` carry no step id and the generation check precedes `apply(..).await`, so after a cancel a stale chunk or error can hit a new step. | `loop/src/lib.rs:245-247`, `host.rs:391-399` |
| R8 | M | One bad session aborts all of `recover()` (`?`). | `admin.rs:192` |
| R9 | M | Calls that fail synchronously recurse (`finish` → `next_batch` → `dispatch`), and there is no cap on calls per step. This risks the stack on small targets. | `loop/src/tools.rs:122-176` |
| R10 | M | Hung tasks stay in `handles` forever; the model task checks cancel only when the stream yields. | `watch.rs:307`, `host.rs:391` |
| R11 | L | A fork point that is not found silently takes the whole parent. Results without a step id are flushed at the end of history, out of order. | `history.rs:60-63, 382-392` |
| R12 | L | `decode` is all-or-nothing, uncapped, and hides field errors behind `Unknown`; v0 migration invents `at: 0` and type `""`. | `jsonl.rs:98-111`, `migrate.rs:149-158` |
| R13 | L | `MemoryBlobs` ids are `len()+1`, so after a delete a `put` overwrites another blob. The SDK testkit is affected. | `host/src/memory.rs:37` |
| R14 | L | The id set is loaded from every registry row and grows without bound. | `host.rs:118, 486-501` |

### 3.2 Security

| Id | Sev | Problem | Evidence |
| --- | --- | --- | --- |
| S1 | H | Three-flag rule, first bypass: flags are noted only on `Ok` outcomes, so attacker text in an `Error` result never sets *untrusted*. | `loop/src/tools.rs:245` |
| S2 | H | Three-flag rule, second bypass: client tools declare their own effects. An app tool that fetches web content and declares none never sets *untrusted*. The skill tools declare no effects, so an imported personal skill is trusted content in the prompt. | `tools/src/registry.rs:92`, `core/src/skills.rs:62` |
| S3 | H | Purge leaves audit records, `app_meters` and the files kit's undo pre-images (file contents); `FileSystem` has no forget. Registry read and delete race. | `host/src/api.rs:309-334`, `toolkit/src/files/memory/undo.rs:34` |
| S4 | M | A user-action token binds (caller, session, approval), not input or decision, and is not used up. The summary is cut at 200 characters; only kit calls get a preview. [nm] | `host/src/traits.rs:89-95`, `loop/src/resolve.rs:92-104` |
| S5 | M | An approval remembered for the session covers every data-changing act in the folder, more than the person saw. | `host/src/kits.rs:202-215` |
| S6 | M | `allow_outward` in an app preset is not limited by the host ceiling. | `preset/src/validate.rs:236-243` |
| S7 | M | `limit_output` passes any output that has a non-text block untouched (size, memory and tokens). The guard checks only top-level types and required fields. | `tools/src/output.rs:320-327`, `guard.rs:49-76` |
| S8 | L | The no-I/O scan matches substrings, so `use std::{fs, ..}` gets past it. Views may answer questions (no `may_decide` check). | `xtask/src/deps.rs:44-53`, `host/src/api.rs:178` |
| S9 | L | The SDK client never refuses a newer `Welcome.schema`; `readable()` is used only in a test. Filed for the SDK, not here. | isonomic-sdk `proto/src/tests_apps.rs:270` |

Checked and fine: no path to another app's ids (uniform `NotFound`); the
files resolver refuses absolute, `..`, home and unknown-label paths and the
service rechecks links; display schemas have no URL or image fields; the
JSON reader in `core/src/display/json.rs` parses only built-in schemas.

### 3.3 Performance

| Id | Sev | Problem | Evidence |
| --- | --- | --- | --- |
| P1 | M | Each step scans the whole log 5+ times (`reply_start`, `request_for`, `plan`, `set_tools`, ask and display retry counts): O(N²) per session. | `loop/src/steps.rs:102,125`, `machine.rs:145`, `ask.rs:52`, `display.rs:37` |
| P2 | M | `plan` clones the whole log for each trim candidate and for each dropped turn, then derives and serialises the request again. Measured at 16 / 62 / 255 / 1,100 ms for 50 / 100 / 200 / 400 turns. | `compact/src/lib.rs:132-164, 230-295` |
| P3 | M | Cold load and fork lookup read the whole registry (`list_meta(None)`), so `recover` is O(N²); `list_sessions` pages by offset and reports `last_seq = 0` when unloaded. | `sessions.rs:147,338-367`, `host.rs:289` |
| P4 | L | `observe` takes the global lock per event; each watchdog tick flushes every session; fan-out clones each event per subscriber; create builds the registry 3 times. | `watch.rs:243,352`, `events.rs:428`, `sessions.rs:83,130` |
| P5 | L | `emit` clones every event; the request is cloned into `Step` for retries; the policy is cloned on every dispatch. | `machine.rs:334`, `steps.rs:139`, `tools.rs:151` |

### 3.4 Cost (model tokens)

| Id | Sev | Problem | Evidence |
| --- | --- | --- | --- |
| C1 | M | `estimate_tokens` is the serialised bytes divided by 4. It overstates for JSON and code and understates 2 to 4 times for multibyte scripts, so the "hard window" promise does not hold for them. | `log/src/model.rs:495`, `compact/src/lib.rs:21-23` |
| C2 | M | Display plus ask schemas are about 7 KB of JSON (~2,000 tokens; `status.md` cites ~700 for display alone), re-sent every step with no stable-prefix hint. | `log/src/history.rs:101-108` |
| C3 | M | The skill catalog's order depends on `last_used` and is rebuilt on reload, so after a restart the system prompt changes and any prefix cache misses. | `skills/src/catalog.rs:158-167`, `host/src/sessions.rs:174` |
| C4 | L | Usage of failed attempts is not metered, and the token budget is checked only before a step. | `loop/src/steps.rs:377` |
| C5 | L | Non-text attachments go out as empty text; the context part repeats in every past user message; trims are tried where they save nothing and drop non-text blocks. | `history.rs:306-311, 371-405`, `compact/src/lib.rs:167-184` |

### 3.5 Coupling

| Id | Sev | Problem | Evidence |
| --- | --- | --- | --- |
| K1 | M | harness-core, the needs-master contract crate, carries the ask, display, kits, skills and offer specs, so widget and kit changes need owner sign-off; the SDK re-exports it all. | `core/src/lib.rs:13-31` |
| K2 | M | Each feature widens host and loop: an `Option` per kit in `Deps`, files and skills hard-coded in `Host::new`, more `MemoryHost` constructors, a growing `Config` with order-dependent builders, ask and display special cases in `dispatch`. | `host.rs:44-51,131-136`, `memory.rs:305-329`, `loop/src/lib.rs:51-220`, `tools.rs:160-167` |
| K3 | L | `ModelRequest`/`ModelEvent` live in harness-log, so the host's `ModelClient` depends on the log crate. harness-preset depends on harness-policy only for data types. | `host/src/traits.rs:10`, `preset/src/lib.rs:21` |
| K4 | L | The test hooks `inject_panic` and `inject_hang` are in the production `Slot`. | `host.rs:101-102` |
| K5 | L | Approval expiry runs on two clocks, the loop `tick` and the host `Approvals::expired`. | `loop/src/tools.rs:367-392` |
| K6 | L | `HostError` is not `#[non_exhaustive]`, though `host-api.md` tells callers to handle unknown variants. The `HostError`-to-wire mapping is kept separately by the testkit and the engine. | `host/src/types.rs:77-106` |

## 4. Optimisation plan

Effort: **S** is under a day; **M** is 1 to 3 days; **L** is a week or more.
Each item is one pull request unless noted.

### Phase 1: correctness and security (all S unless marked; no schema change)

| # | Change | Fixes | Effort |
| --- | --- | --- | --- |
| 1 | Clear the inbox before `stop_with` on a fault. Add a test with a queued message plus `Input::Fail`. | R1 | S |
| 2 | Reset `flushing` with a drop guard and run `flush` inside `CatchUnwind`. When an append fails: retry transient errors, cancel the session's tokens, publish `failed`. | R4, R5 | M |
| 3 | `recover` records a failure per session and continues. | R8 | S |
| 4 | Note flags for every call that ran with content, whatever the outcome. Client tool results from apps that are not first-party count as untrusted. Personal-root `skill_view` ingests untrusted content (check whether the core effect change needs [nm]). | S1, S2 | S |
| 5 | Purge also clears the audit, `app_meters` and files pre-images (`FileSystem::forget`), and refuses appends for the app while it runs. | S3 | M |
| 6 | Add a step id to `Input::Model` and `Input::ModelError`; the loop drops mismatches. | R7 | S |
| 7 | Keep each summary and place the note next to it. Share one `SUMMARY_TOKENS`. Check the window again after `summarized()`. | R6 | S |
| 8 | Smaller fixes: `limit_output` measures every block; a ceiling for `allow_outward`; a loop with a per-step cap instead of recursion; a counter for `MemoryBlobs`; a parse-based no-I/O scan. | S6, S7, R9, R13, S8 | S each |

### Phase 2: state that survives a restart

| # | Change | Fixes | Effort |
| --- | --- | --- | --- |
| 9 | A `PresetStore` engine trait (memory version plus contract). Load fails closed (`InvalidPreset`) instead of falling back to `chat`. | R2 | M |
| 10 | Record the limits and the catalog text in `session.start`, and rebuild the meter from `step.end` usage. [nm] | R3, C3 | M |
| 11 | `SessionStore::get_meta(id)` and a cursor-paged, filtered `list_meta`; keep `last_seq` in the row; a durable high-water mark for ids. | P3, R14 | M |

### Phase 3: cost per step (targets checked on the Intel Mac via `cargo xtask report`)

| # | Change | Fixes | Effort |
| --- | --- | --- | --- |
| 12 | `estimate` without cloning: size each trimmable result once and subtract savings; chain the extra events onto the log. Target: `plan` under 5 ms at 400 turns. | P2 | M |
| 13 | Incremental indexes in the loop: last tools, current system prompt, retry sets per turn. Rebuild the request on retry instead of storing it. | P1, P5 | M |
| 14 | Incremental history: keep the derived messages and apply each new event, with `request_for` kept as the oracle in replay tests. | P1 | L |
| 15 | Estimate tokens per part by character class, with a safety margin, and optionally a tokenizer hook on `ModelClient::caps`. | C1 | M |
| 16 | A stable-prefix marker on system plus tools in `ModelRequest`; stable catalog order; context part only in the last turn; no empty attachments; meter failed attempts; measure widget schema tokens per request. | C2-C5 | M |
| 17 | Host hot paths: flush only dirty sessions, share events as `Arc` in fan-out, index open calls and artifacts. | P4 | M |

### Phase 4: coupling (after phases 1 and 2)

| # | Change | Fixes | Effort |
| --- | --- | --- | --- |
| 18 | Split a `harness-specs` crate (ask, display, kits, skills, offer) out of harness-core; core keeps the events and `ToolSpec`. The SDK keeps its paths through re-exports. [nm] | K1 | M |
| 19 | One `Kit` trait with tools plus lifecycle (open, fork, forget, purge); `Deps.kits: Vec<Arc<dyn Kit>>`; a `MemoryHost` builder. | K2, S3 | M |
| 20 | A `ToolOffer` computed once from preset, caps and registry; one trait for validated client widgets with one retry counter. | K2 | M |
| 21 | Move `ModelRequest`/`ModelEvent` and policy data types to core (or `harness-model`); test hooks behind a feature; one expiry clock; `HostError` `#[non_exhaustive]` with a shared `code()`. | K3-K6 | S each |

### Order and dependencies

- Phase 1 items are independent; do 1, 2 and 4 first.
- Items 10 and 18 need needs-master sign-off; Phase 3 proceeds meanwhile.
- Item 14 depends on 13.
- Item 19 later absorbs the purge half of 5; 5 does not wait for it.

## 5. Open questions

1. Pin a preset snapshot in the log ([nm]), or is a preset store enough
   (items 9 and 10)?
2. Should a user-action token be single-use and bound to an input hash
   (S4)? Needs the engine's broker and the SDK.
3. Is answering questions open to Views on purpose (S8)?
4. For isonomic-sdk `docs/requests.md`: refuse a newer `Welcome.schema`
   (S9), commit a lockfile, move the pin to `50b4041`.

## 6. Method

- Four read-only passes (core/log/compact; loop/tools/policy/preset;
  host/toolkit/skills; SDK boundary and CI); every H finding, R6 and R13
  were rechecked in the source. R7 and R9 are reasoned, not reproduced.
- `plan` timings: a scratch release benchmark on Linux, since deleted.
- The isonomic-research-sweep template was not in this workspace, so the
  section layout here is this review's own; check it against the template
  before copying to isonomic-research.

# How tests are written

Every test runs on one machine, with no network, no other process and no
real model. The pieces below give a test a scripted model, faults to
inject, suites a real backend must pass, and fixtures that hold the log
format still.

## The scripted model

`harness_host::scripted::ScriptedModel` stands in for the model. Each
request takes the next reply of its lane.

- **Lanes.** A request belongs to the first lane added with
  `ScriptedModel::lane` that picks it (`Lane { name, pick }`), else to
  `title` or `summary` when its system text is that step's prompt, else to
  `reply`. `push`, `text`, `calls`, `fail` and `fault` queue on `reply`;
  `push_on` and `text_on` queue on any lane. A reply is `Reply::Events`,
  `Hang` (events, then silence), `From` (built from the request) or
  `Stream`. An added lane may not reuse a name.
- **Lenient and strict.** By default a request whose lane is empty takes
  the next reply of the reply lane, as one queue did before lanes, and
  with that empty too is answered "OK.". `strict()` turns this off: an
  empty lane is an error (`model.script_exhausted`), a request larger than
  the reported context fails with `context.overflow`, and
  `finish()` says which lanes have replies left, so a test can end by
  asserting `finish() == Ok(())`. New tests use strict mode.
- **The request record.** Every request is kept with its lane:
  `seen()` gives `Seen { lane, request }`, `lanes()` the lane names in
  order, `left(lane)` what is queued.
- **The request check.** Each request is held to `check_request` (below).
  A request that fails it is answered with `test.bad_request` and the
  violations. `unchecked()` turns the check off for a test that sends a
  bad request on purpose. `allow_empty_system()` lets an empty system text
  through and keeps every other rule, for sessions on presets that set no
  persona text.
- **Other settings.** `set_context(tokens)` changes the reported context
  size (default 32,768); `without_tools(model)` reports a model that does
  not call tools; `use_clock` sets the clock a slow reply waits on (a
  `MemoryHost` sets its own).

## The request check

`harness_log::check::check_request(request, resume)` lists what is wrong
with a model request, in rule order, and returns nothing when it is well
formed:

- an empty system text;
- a tool result for a call no earlier assistant message made;
- a call with no result, or with more than one, before the next assistant
  or user message (`resume` exempts the calls of the last assistant
  message);
- two calls with one id, and a call with no tool name;
- content a privacy tag is for, without the tag: `TAG_RULES` lists the
  rules, each a tag, a label and a test of the request. Today there is
  one: a memory reference needs `contains_memory`;
- a prefill that does not end on an assistant message.

To add a tag rule, add a `TagRule` to `TAG_RULES`; every test then holds
its requests to it.

`harness_log::render::context_snapshot(request)` renders a request as
lines a reviewer can read: the system text and tool set as a size and a
digest, then one line per part, each cut at 160 characters.

## Model faults

`ModelFault` names a way a model stream goes wrong. `ScriptedModel::fault`
queues one on the reply lane.

| Fault | What the stream does |
| --- | --- |
| `ResetBeforeFirst` | fails at once, `model.unreachable` |
| `DisconnectAfterPartial(text)` | text, then `model.stream_closed` |
| `EndWithoutDone(text)` | text, then ends with no final event |
| `Empty` | a final event with no content |
| `Stall` | nothing, for good |
| `Malformed { tool, raw }` | a call whose input is not JSON |
| `RateLimit(ms)` | `model.rate_limited`, the wait in the message |
| `ServerError` | `model.server_error` |
| `Overflow` | `context.overflow` |
| `MaxTokens(text)` | text, then a final event with stop `MaxTokens` |
| `Slow { ms, text }` | the reply, held until the clock has moved `ms` |

`name()` gives a short name for each (`reset`, `partial`, `no_done`,
`empty`, `stall`, `malformed`, `rate_limit`, `server_error`, `overflow`,
`max_tokens`, `slow`). The transient ones carry `transient`; overflow does
not.

`mix(seed, n)` draws `n` entries from a fixed table with a seeded
generator (`Lcg`): a plain reply 48 times in 100, `Slow` and
`DisconnectAfterPartial` 10 each, `ResetBeforeFirst`, `EndWithoutDone`,
`Empty` and `RateLimit` 5 each, `ServerError` 4, and `Stall`,
`MaxTokens`, `Overflow` and `Malformed` 2 each. The same seed gives the
same mix on every machine.

## The soak test

`crates/harness-host/tests/soak.rs` runs 500 reply steps under the seeded
mix (seed 42), on the test preset with a five second hang time and no summaries,
and a host clock the test moves by hand, so slow replies take no real time. It holds that every turn ends, every call has one
result, and every request the model saw is the one the log rebuilds
(`request_for`) and passes `check_request`. A turn that uses more queued
entries than it was given fails its next request as strict mode says and
ends failed; that is allowed.

## The fault plan and its wrappers

`harness_core::fault::FaultPlan` is a plan of faults a test gives to a
fake. A wrapper asks the plan with the operation's name before each call:

- `fail_n(op, n)` fails the next `n` calls; `always_fail(op)` every call;
- `hang(op)` makes every call never complete;
- `panic_once(op)` panics the next call with `"fault plan: <op>"`;
- `clear()` drops the rules and keeps the counts;
- `hits(op)` counts calls that met a fault and `calls(op)` every call;
  `"*"` matches any operation. A wrapper that narrows its faults calls
  `pass(op)` for the calls outside them so `calls` stays whole.

The wrappers are in library code so every repository can use them:

| Wrapper | Wraps | Operations | A failure is |
| --- | --- | --- | --- |
| `harness_log::faults::FaultyStore` | a session store | `append`, `read`, `put_meta`, `get_meta`, `list_meta`, `purge` | `StoreError::Backend("fault plan")` |
| `harness_toolkit::faults::FaultyFiles` | a file system | `stat`, `list`, `read`, `search`, `write`, `rename`, `trash`, `undo` | `test.fault` |
| `harness_toolkit::faults::FaultyExec` | an exec backend | `run` | `test.fault` |
| `harness_toolkit::faults::FaultyEgress` | an egress | `check`, `read` | `web.failed` |

`FaultyStore::only` narrows `append` faults to batches holding an event
of one type; `unreadable` makes one session's `read` always fail. With an
empty plan a wrapper is the service behind it, and the suites run over it
to prove so. `crates/harness-host/tests/crash.rs` drops a host mid-turn
and starts a new one over the same store: the open turn is sealed, a call
without a result is cancelled and no tool runs again.

## Contract suites

A contract suite is a set of cases every backend of a service must pass:
files, shell, web, browser, grants, skills, memory, user actions and the
session store (`harness_log::store::contract`). The fake runs it in this
repository; the engine runs it over its real backend.

- Each suite has `CASES`, its case count, and `tally(make)` (the shell
  suite takes a `Bench`), which runs every case over a fresh service and
  returns a `harness_core::contract::Tally`: `ran` and `skipped`.
- A case runs through `Tally::case(name, ...)`. A panic in a case is
  raised again as `<name>: <message>, at <file>:<line>:<column>`, with
  the place the case first panicked, so the failure says which case broke
  and where. A payload that is not text reads `panicked with a non-text
  payload`.
- `check_tally(&tally, CASES, &absent)` fails when no case ran, when a
  case was skipped without a capability or for one the backend has, or
  when ran plus skipped is not `CASES`. A backend passes the capabilities
  it lacks as `absent`; a case is skipped with `Tally::skip(name,
  capability)`. `run` is `tally` plus `check_tally` with nothing absent.
- `harness_core::contract::wait` polls a future to its end without a
  runtime. Between polls the thread sleeps until the future's waker is
  woken, from any thread, or for at most a millisecond, so a future that
  waits on I/O or another thread is waited for. It panics with `did not
  finish` once it has slept `WAIT_MAX` (10 seconds) without being woken,
  or has been woken `WAKES_MAX` times, so a service that never answers
  fails the case; `with_wait_limit` sets a shorter bound for a test.
  `crates/harness-core/tests/wait.rs` covers futures that take real time. The shell
  suite's `Bench::wait` defaults to it; a real backend whose futures need
  a runtime or wall time overrides `Bench::wait`.
- A canary is a deliberately broken service, kept in the tests to show
  the suite fails on it: `crates/harness-log/tests/store_faults.rs` (a
  store that reads the wrong session's log), `harness-memory/tests/store.rs` and a shell backend with no
  process limit in `harness-toolkit/tests/tally.rs`. A new case needs a canary that
  breaks it.
- The session store suite has 13 cases. Besides `tally` and `run` it has
  `names()`, `run_case(name, store)` (one case by its name) and
  `failures(make)`, which runs every case whatever fails and lists the
  failed ones with what was seen. A store must refuse a batch whose
  first seq is not its last plus one with `StoreError::Conflict
  { expected, found }` naming both seqs, keep none of a refused batch,
  and read the tail after any seq. `MemoryStore` answers a read of a
  session it never stored with `StoreError::NotFound`; the suite takes
  that or an empty log. `crates/harness-log/tests/store_contract.rs`
  holds a canary that keeps gaps.

- **The model client**: `harness_host::model_contract::run(&bench)`
  gives a `Report` of twelve cases: text and usage, cancel, prefix reuse
  (two), the error classes (seven) and the reported capabilities.
  `Report::assert_complete(may_skip)` fails unless every case ran in
  order or is named. An engine may name the two cache cases when its
  server keeps no prefix, and `unreachable_is_transient`,
  `timeout_is_transient`, `overloaded_is_transient` and
  `rate_limit_carries_retry_after` when it has no way to cause them. The
  scripted model runs all twelve, with `cached(true)`, which reports the
  prefix a request shares with the last one of its cache key.
  `usage(Usage)` fixes what every finish reports and `seen_hints()` lists
  the hints received.

## Snapshots

A snapshot is a committed file a test compares with what the code makes
now. A change shows up in review as a diff of the snapshot. Run the test
with `UPDATE_SNAPSHOTS=1` to rewrite it, then read the diff:

- `cargo test -p harness-core --test specs`: every tool spec, with its
  size (the check also holds the kit and skill specs at their size);
- `cargo test -p harness-host --test codes`: every error code
  (`harness_core::all_codes()`, sorted);
- `cargo test -p harness-log --test render`: the context after a
  compaction, as `context_snapshot` renders it;
- `cargo test -p harness-toolkit --test browser`: the page text.

## Fixtures

`fixtures/` holds recorded session logs (see `fixtures/README.md` for the
list). `cargo xtask fixtures` regenerates them and must leave no diff.

- **The change ledger**, `fixtures/CHANGES.json`: one entry `{fixture,
  digest, release, reason}` for every change to a fixture's bytes,
  append-only. The last entry for a fixture must carry the digest
  `MANIFEST.json` has for it, so a change to a fixture's bytes comes with
  a reason. `release` is the harness version the change was made in.
- **Request digests**, `fixtures/REQUESTS.json`: the combined digest of
  the requests each fixture rebuilds to. `cargo xtask replay` fails when
  a fixture's requests no longer rebuild to it and names both digests;
  `cargo xtask replay --write` rewrites the file. It also fails on a fork
  whose parent is missing.
- **Re-runs**, `cargo xtask replay --rerun [fixture]`: drive a fresh
  in-memory host from the fixture's own log (the person's inputs, the
  model's replies, the engine tools' results as logged) and compare the
  two logs line by line, without times and ids
  (`harness_host::rerun::{derive, rerun, normalise, first_difference}`).
  A log names its preset only by id and version, so only a session on a
  built-in preset at the version the harness ships can run again. The
  others are listed in `fixtures/RERUN.json` as `{"skip":[{fixture,
  reason}]}`. A listed fixture that re-runs cleanly fails the command, so
  the list only shrinks, and a new fixture is never listed.
- **The faults fixture**, `faults-model`: written by the loop on the test
  preset, covering stream closed, unreachable, busy, a malformed call,
  server errors and a reply cut at its limit. It is re-run from its own
  log.
- No committed test data names a folder of the machine it was written on
  (`crates/harness-testkit/tests/hygiene.rs`).

## No network, no processes, no clock

`cargo xtask deps` reads Rust source as tokens, so comments and strings
do not count. In a library crate's `src/` it refuses the standard
library's file, network, process, environment and OS modules, the
standard streams and the system clock (time comes from `Clock`). In its
`tests/` it refuses the network and process modules only: tests may read
and write files (snapshots) and read the environment. A glob import or an
alias of a module that holds a forbidden path is refused too, since what
it brings in cannot be followed.

## The checks

Before a pull request: `cargo fmt --all`, `cargo clippy --all-targets
--all-features -- -D warnings`, `cargo test`, `cargo xtask deps`,
`cargo xtask replay` and `cargo xtask fixtures`.

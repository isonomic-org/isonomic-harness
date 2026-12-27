# Session event schema v1

The platform's main contract. Defined in `harness-core` (`SessionEvent`,
`Event`), with a JSON Schema in `crates/harness-core/schema/`: the root
`session-event.v1.json` (`harness_core::JSON_SCHEMA`: the envelope and the
shared scalars) and six parts (`harness_core::SCHEMA_PARTS`):
`events-session.v1.json`, `events-turn.v1.json`, `events-tool.v1.json`,
`blocks.v1.json`, `capture.v1.json` and `process.v1.json`. A `$ref` into
another file reads `"<file>#/$defs/<name>"`. A bundler copies every part's
`$defs` into the root's and rewrites those references to
`"#/$defs/<name>"`; a name defined twice is an error
(`harness_testkit::schema_check::bundle`). The bundle validates what the
single file did. Version 1, revision 6.

Status: **published, not yet frozen.** It freezes at the Milestone 0 gate.
Until then any change is additive where possible and is listed in
`status.md`. After the freeze, changes are additive only.

## Versioning

- `SCHEMA_VERSION` (1) changes only with a migration, one version at a time.
  Readers refuse a newer version.
- `SCHEMA_REVISION` (6) counts additive changes: new event types, new block
  types, new optional fields, new enum values. Readers accept any revision
  of their version.
- A log file's header names the lowest revision that covers every event in
  it (`LogHeader::for_events`), not the writer's, so every log written
  before keeps its bytes, header included. An event of a type this build does not know
  counts as this build's revision.
- **Every consumer must render what it does not know generically:** an
  unknown event as a generic, collapsible block; an unknown block likewise;
  an unknown enum value as its raw string. In Rust these arrive as
  `Event::Unknown`, `Block::Unknown` and each enum's `Other(String)`. A
  malformed known event is an error, never "unknown".
- The schema version travels in the SDK handshake and in the JSONL header.

## JSONL interchange

A generation is one UTF-8 file. Line 1 is the header:

```json
{"format":"isonomic.session-log","version":1,"revision":1}
```

Every further line is one event. A file may hold several sessions (a fork,
a delegated child); each line names its session, and each session's `seq`
runs 1, 2, 3, … in file order. Objects are written with sorted keys inside
`Value`s and in declaration order elsewhere, so the same events always give
the same bytes.

## Envelope

| Field | Type | Meaning |
| --- | --- | --- |
| `session` | id | The session. |
| `seq` | integer ≥ 1 | Position in the session, no gaps. Subscribers resume from the last `seq` they saw (0 for none). |
| `at` | integer | Persisted at, milliseconds since the Unix epoch, UTC. |
| `turn` | id, optional | The turn, for events inside one. |
| `step` | id, optional | The step, for events inside one. |
| `type` | string | The event type. |

Ids are opaque strings. Compare them; never parse them.

## Events

| Type | Payload | Notes |
| --- | --- | --- |
| `session.start` | `class`, `app`, `principal {kind, id?}`, `preset {id, version}`, `parent? {session, call}`, `profile?`, `model?`, `limits? {tokens?, steps?, wall_ms?, cost_micros?}`, `components? {show?, ask?, catalog?, batch?}` | Always seq 1. `model` is the model the person picked for the session, replacing the preset's; absent, the preset's model. `limits` are the limits the session was created with: each tightens the preset's for every turn; absent, the preset's alone. `components` are the UI components the app offered (`docs/components.md`); absent, the preset's. |
| `session.status` | `status` (`active`, `awaiting_client`, `failed`), `reason?`, `calls?`, `deadline?` | Beyond the first eighteen; see below. |
| `forked` | `from`, `at_seq`, `after_turn?`, `reason` (`edit`, `regenerate`, `branch`) | Seq 2 of a fork. History = parent events 1..`at_seq`, then this log. |
| `system` | `origin` (`preset`, `context`, `notice`), `text`, `context? {date, time_zone, language, location?, folders?}`, `memory? [memory_ref]`, `memory_policy?` (`used`, `withheld`, `off`) | `text` is exactly what the model sees. On the context record, `memory` lists the revisions placed in context and `memory_policy` says whether memory was used. |
| `turn.start` | `cause` (`user`, `continue`, `wake`, `delegate`), `wake? {source, id}` | |
| `user` | `content` (blocks) | |
| `step.start` | `purpose` (`reply`, `title`, `summary`), `model`, `params {max_output_tokens, reasoning, options?}`, `memory_policy?` (`used`, `withheld`, `off`), `tools?` | `tools` appears when the tool set differs from the last step that had one. `memory_policy` is the request record's memory policy. |
| `assistant` | `content`, `stop` (`end`, `tool_use`, `max_tokens`, `cancelled`), `stream`, `usage?`, `continues?` | Tool calls follow as `tool.call`. |
| `attempt` | `outcome` (`error`, `cancelled`, `refused`), `error?`, `content?`, `usage?`, `retry?`, `will_retry?` | Never model history. |
| `tool.call` | `call`, `tool`, `kind` (`engine`, `client`, `cell`, `display`), `input`, `input_raw?`, `effects?`, `batch?`, `child?` | |
| `tool.result` | `call`, `outcome` (`ok`, `error`, `denied`, `timeout`, `cancelled`), `content?`, `error?`, `truncated?`, `duration_ms?`, `display?` (`shown`, `retry`, `fallback`), `meta?` | Exactly one per call, even if the step fails. `display` is on a display call's result only (`docs/display.md`). |
| `approval.request` | `approval`, `call?`, `summary`, `rule` (`acts_outward`, `executes_code`, `three_flag`, `autonomy`, `grant`), `effects?`, `expires_at?`, `scope? {kind, id, label}`, `preview? [{label, value}]`, `reversible?`, `remember?` (`once`, `session`, `always`), `confirm?` (`click`, `typed`), `calls?` | For a kit call, `effects` are the ones the call is judged on and `remember` is the longest answer the person may be offered. `confirm` absent is a click; `calls` lists every call of a batch, `call` first. |
| `approval.decision` | `approval`, `decision` (`allow`, `deny`), `basis` (`user`, `ambiguous`, `timeout`, `policy`, `cancelled`), `by {scope, app?}`, `answer?`, `reason?`, `remember?` | An ambiguous answer is `deny` with basis `ambiguous`. |
| `question` | `question`, `call?`, `prompt`, `options? [{id, label}]`, `multiple?`, `free_text?` | From the ask-user tool. |
| `answer` | `question`, `selected?`, `text?`, `skipped?`, `by` | |
| `artifact` | `artifact`, `version` (from 1), `op` (`create`, `update`), `title`, `media_type`, `blob`, `bytes`, `call?` | The body lives in the blob store. |
| `title` | `title`, `source` (`model`, `heuristic`, `user`) | Renaming is another title event. |
| `step.end` | `outcome`, `duration_ms`, `usage?` | |
| `turn.end` | `stop` (`done`, `cancelled`, `failed`, `budget`, `rejected`, `refused`, `interrupted`), `steps`, `duration_ms`, `usage`, `reason?`, `error?`, `budget? {kind, limit, used}` | |
| `compacted` | `through_seq`, `trimmed? [{call, original_bytes, head_bytes, tail_bytes}]`, `summary? {text, turns}`, `tokens_before`, `tokens_after` | `summary.text` is a summary step's text, or the fixed note "Earlier messages are not shown to the model." when turns were left out to fit the model's window with no model step. |
| `memory` | `op` (`created`, `revised`, `deleted`), `ref {id, revision, hash}`, `scope` (`user`, `app`, `agent`), `evidence_seq?` | One per change a session makes to the memory store. A reference, never the text. For `deleted`, `ref` is the revision that was current. |
| `capture.start` | `capture`, `kind` (`dictation`, `voice_input`, `meeting`, `screen_watch`), `sources` (`mic`, `system`, `screen`), `role?`, `language?`, `title?`, `by {scope, app?}` | Revision 3, as the three below. A person started a capture. |
| `transcript` | `capture`, `n`, `source`, `start_ms`, `end_ms`, `text`, `said?`, `language?` | One finished stretch of speech; `n` is 1, 2, 3, … per capture. `said` is what the recogniser first wrote, where `text` differs. |
| `capture.end` | `capture`, `reason` (`stopped`, `cancelled`, `limit`, `revoked`, `failed`), `duration_ms`, `speech_ms`, `segments`, `lost_ms?`, `dropped? {empty?, stock?, repeat?}`, `cut?`, `error?` | Exactly one per `capture.start`. |
| `capture.delivered` | `capture`, `app? {id, name}`, `method?` (`element`, `paste`, `keys`), `chars?`, `outcome` (`ok`, `empty`, `refused`, `failed`, `unknown`), `polish?` (`rules`, `model`, `rules_fallback`), `text?`, `error?` | Where a dictation's text went. |

### Blocks

`text {text}`, `reasoning {text, elapsed_ms?}`, `attachment {blob, name,
media_type, bytes, text?}`, `mention {target, id, label}`, `json {value}`,
`memory_ref {id, revision, hash}` (`hash` is a salted SHA-256 over the
store's salt and the revision's text, lowercase hex; the text stays in the
memory store, and the salt keeps a short text from being guessed).

### The compact stream

`assistant.stream` is a list of `[block, bytes, at_ms]`: `bytes` of UTF-8
were appended to `content[block]`, `at_ms` after the step started. Chunks are
coalesced (at most one every 100 ms; longer on slow profiles) and always
end on a character boundary.
Playing them in order rebuilds the reply at its original pace; a fixture
player synthesizes live deltas from them.

### Live deltas (not stored)

`LiveDelta {session, turn, step, after_seq, block, kind (text, reasoning,
tool_input, tool_output), text, call?, tool?}` on a separate, lossy
channel. The durable `assistant` event that follows replaces them. A
`tool_input` delta is a show or ask call's input while the model writes
it, a `tool_output` delta a running call's output; both name `call` (the
id the call is recorded with) and `tool`, and `block` is the call's
place in its step. The call's `tool.call` and `tool.result` replace them.

## Order within a session

```
session.start                      seq 1
forked                             seq 2, forks only
system(preset)                     before the first turn
turn.start
  user                             cause user
  system(context)                  turns with user input, when the preset enables the context link
  step.start(reply)
    assistant | attempt+           attempts before a retried success
    tool.call*
    (approval.request approval.decision)?   per gated call, before it runs
    (question answer)?                      for ask-user
    session.status(awaiting_client)?        a client tool's app is gone
    artifact*                               written by a tool
    tool.result*                            completion order
  step.end
  … more steps
turn.end
step.start(title) assistant step.end title   post-turn, after turn.end
session.status(active)?                      the app reconnected
```

A turn with rejected input is `turn.start`, `user`, `turn.end(rejected)`.
A heuristic title is a lone `title` event after `turn.end`.

## Model history (derived)

`derive_history()` (harness-log) builds each request from the log alone:

- System prompt: the latest `system(preset)`. Context: each turn's
  `system(context)`, placed before that turn's user message.
- Included: `user`; `assistant` blocks of `reply` steps except reasoning;
  `tool.call` with its `tool.result`.
- Left out: `attempt` (errors, cancellations, refusals), turns that ended
  `rejected` or `refused`, and every `title` or `summary` step.
- A cancelled reply (`stop: cancelled`) stays, sealed with its partial text.
  A later `assistant` with `continues` extends it in place.
- `compacted` applies from its position on: trimmed results keep their first
  `head_bytes` and last `tail_bytes`; summarized turns are replaced by the
  summary text.
- A fork's history is the parent's through `at_seq`, then its own. A fork
  whose `at_seq` is not in the parent's log has no history: it is not
  loaded, rather than given the whole parent.
- Tool results follow their assistant message in call order. A
  `tool.result` without a step id goes with its call's step while that
  step is open, and otherwise where it stands in the log, before the next
  message.
- The request's model, parameters and tools come from `step.start` (tools
  from the last `step.start` that carried them).
- A `memory_ref` block reaches the request as a reference. A request that
  carries one has the privacy tag `contains_memory` (`privacy` on the
  request; absent when empty, so untagged requests encode as before),
  unless its `step.start` records `memory_policy` `withheld` or `off`. The
  model gateway routes on it. On the context record the references are
  placed as one framed `<user_notes>` text, and in a tool result where
  they stand. With `memory_policy` `withheld` or `off` each reference is
  `[memory withheld]`. Resolving a reference to its text happens outside
  the log (`harness_log::recall`); a revision that is gone becomes
  `[memory deleted]` and is listed in the request's `redacted`
  (absent when empty), so a request that resolves in full encodes as
  before (`docs/memory.md`).

## Events beyond the first eighteen

The design began with eighteen durable events. Two more are needed (and the memory
spec adds a third, below):

- **`session.start`** makes every log self-describing (class, owner app,
  principal, preset, parent, hardware profile), so an exported generation
  replays without the registry.
- **`session.status`** records *awaiting client* and *failed* in the log.
  The client-gone fixture and the crash-isolation gate need both, and the
  log is the truth.

Four additive pieces come from the approved "Spec: Isonomic memory" (§10),
added before v1 freezes so the memory tools can ship later with no schema
change: the `memory_ref` block (id, revision, salted hash), the `memory`
event, the `contains_memory` tag on model requests, and the memory policy
field (`used`, `withheld`, `off`) on the context record and the request
record. All optional fields are omitted when empty, so existing logs and
request digests are unchanged (`docs/memory.md`).

Refusals are `attempt` events with outcome `refused`: they are failed
requests, never model history, and cannot be regenerated. A cancelled reply
is kept as `assistant` (`stop: cancelled`) plus an `attempt` (`cancelled`)
recording the cut request. Post-turn steps run after `turn.end`, so a reply
is finished for the person before its title arrives.

## Revision 1: display widgets

Additive, per "Display widgets: spec v1" (`docs/display.md`): the tool kind
`display`, and the optional `display` on `tool.result`. No new event type.
Logs without display calls are unchanged line for line; only the header's
`revision` reads 1.

## Tool kits (within revision 1)

Additive, per the tool-kits frame (`docs/kits.md`), and kept within
revision 1 so that every existing log stays byte for byte, header included:

- The effect `modifies_data` and the approval rule `grant`.
- `scope?` on a tool spec (`folder`, `web`, `site`, `skills`): the kind of
  thing a kit tool acts on. A spec without it is not a kit tool.
- On `approval.request`: `scope?`, `preview?`, `reversible?`, `remember?`.
  On `approval.decision`: `remember?`, what the person chose, held to the
  request's.
- `meta?` on `tool.result`: structured facts a kit reports beside the
  content (sizes, exit codes); never model history.
- `folders?` on the context record: the linked folders' names, when the
  session offers a folder tool.

Every field is optional and omitted when empty, so a log with no kit calls
is unchanged byte for byte; the fields, not the revision, say a log
carries them. Scope kinds and remember values are open.

Tools (`docs/tools.md`) add no field: `tool.result.meta` may hold
`coerced`, `named`, `repaired`, `forwarded`, and for a connection
`connection`, `label`, `operation`, `needs`. A cut text says
`[cut: N bytes left out]`, kept or not. New codes: `tool.cut`,
`tool.repeat`, `tool.too_many`, `result.*`, `connection.*`.

## Ask widgets (within revision 1)

Per "Ask widgets: spec v1" (`docs/ask.md`): the `AskSpec` set in
`harness_core::ask`, and nothing else. No event type, tool kind, field or
wire call was added, so the event schema and the revision are unchanged and
every existing log stays byte for byte. An ask call is a `tool.call` of
kind `client`; its answer is the `tool.result`'s content. The error codes
`ask.invalid` (the loop refused the input) and `ask.unreadable` (the app
could not read the answer) appear in `tool.result.error.code`, which is
open.

## Limits on `session.start` (within revision 1)

Additive: `limits?` on `session.start`, an object with any of `tokens`,
`steps`, `wall_ms` and `cost_micros`. It records the limits a session was
created with, which until now lived only in the host's memory and were
lost when it restarted. Without limits none is written,
so every existing log is unchanged. A fork carries its parent's.

## Components on `session.start` (within revision 1)

Additive: `components?` on `session.start`, an object with any of `show`
(at most 5 display widget names), `ask` (at most 5 ask widget names) and
`catalog` (text, 1 to 4096 bytes). It records the UI components the app
offered the session at creation (`docs/components.md`), so a restarted
host and a fork offer the same ones and keep the same system text. Without a set
none is written, so every existing log is unchanged. A reader keeps a name
it does not know. The codes
`display.limit` and `ask.limit` appear in `tool.result.error.code`, which
is open.

## Gates and the widget tier (within revision 1)

Additive, each absent unless used, so every existing log and fixture is
unchanged byte for byte:

- `confirm?` on `approval.request`: `typed` when the call cannot be undone
  and no grant allows it without asking; absent means `click`.
- `calls?` on `approval.request`: a batch, 2 or more call ids, `call`
  first; one `approval.decision` decides them all.
- `batch?` on `session.start.components`: the app draws batch approvals.
  `show` and `ask` there take up to 16 names: widgets of the tier do not
  count toward the 5 core ones.
- Live deltas: `call?`, `tool?` and the kind `tool_output` (not stored).

The codes `widget.unknown` (a `find_widget` call for nothing it can
find) and the new specs `show_cards`, `show_recommendation` and
`ask_review` need no schema change. `docs/components.md` has the rules.

## Revision 2

A file's header says 2 only when one of its events holds an item below
(`harness_core::Revised`); every other file keeps revision 1.

- `carry?` on `compacted.summary`: the summarised turns whose typed user
  text is shown word for word after the summary, in log order.
- `retry_after_ms?` on the error object of `attempt` and `turn.end`: the
  wait the model server asked for, in ms. Set by a model client only.
- An event of a type this build does not know counts as this build's
  revision.

Error codes the runtime starts to write (codes are open strings and do
not raise a file's revision): `context.overflow`, `model.empty`,
`model.output_limit`, `model.unreachable`, `model.overloaded`,
`model.rate_limited`, `model.bad_request`, `model.unknown`,
`loop.repeated_calls` and `loop.repeated_text` on `attempt` and
`turn.end`; `tool.cut_off` and `tool.not_now` on `tool.result`.

Rules that add no item:

- A `system` event with origin `notice`, a turn id and the wrap-up text is
  part of model history.
- A summary step may be followed in its turn by no `compacted` event: its
  summary was not kept.
- A reply step may end `failed` and be followed by a `compacted` event and
  another reply step in the same turn.
- A `user` event appears only right after `turn.start`.

## Revision 3

Captures: the events `capture.start`, `transcript`, `capture.end` and
`capture.delivered`, and the scope kinds `audio` and `typing`. The rules
are in `docs/captures.md`.

## Revision 4

Permissions: scope kinds `screen`, `app`, `store`; privacy tags
`contains_screen`, `contains_transcript`; `outside_frame` and `policy` on
`session.start`. The rules are in `docs/permissions.md`.

## Revision 5

Processes: `process.ended` (`process`, `code`, `reason`), `process.stopped`
(`process`, `by`) and `process.typed` (`process`, `chars`; never the
text). None holds output. The first two give the model one line in the
next request. Shell result meta adds `terminal`, `waiting`, `ended`,
`kept`, `lost` and `limits`. The rules are in `docs/kits-shell.md`.

## Revision 6

The approval rule `sensitive`: a file that usually holds secrets. New
`files.*` codes and meta fields raise no revision (`docs/kits-files.md`).

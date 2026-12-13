# Components a session is offered

An app draws two kinds of UI component the model asks for by calling a
tool: **show** components (display widgets, `docs/display.md`) and
**ask** components (ask widgets, `docs/ask.md`). The harness never learns
how a component looks or where it sits on screen. It decides three
things: which components the model is offered, what the model reads about
them, and how many it may use in one turn.

Code: `harness_core::components` (the set, its checks, the offer and the
turn rule), `harness-loop` (`Config::with_components`, `src/display.rs`,
`src/ask.rs`, `src/widgets.rs` for the widget tier, `src/gates.rs` for
batch approvals, `src/stream.rs` for streaming), `harness-host`
(`CreateOptions.components`, `src/actions.rs` for answers and component
actions), the `components` fixture.

## The set an app offers

`CreateOptions.components: Option<Components>` on `create_session`:

| Field | What |
| --- | --- |
| `show` | Display widget names the app can draw, at most 5 core ones (`MAX_SHOWS`); widgets of the tier do not count. |
| `ask` | Ask widget names the app can draw, at most 5 core ones (`MAX_ASKS`); widgets of the tier do not count. `ask_user` is not one: it is an engine tool the preset lists, offered on every model. |
| `catalog` | Optional text telling the model when to use each component, at most 4096 bytes (`CATALOG_MAX`), plain text (no control character but newline and tab). From a first-party app only. |
| `batch` | The app draws one approval over several calls (a confirmation card). Default `false`, and then not written. |

`Components::check` refuses, as `HostError::InvalidInput` with the reason,
a name that is not a known spec, a name listed twice, more than 5 of a
kind, and a blank or oversized catalog. A catalog from an app that is not
first-party is refused (`Only a first-party app may send a component
catalog.`): it becomes system text, which no other app may write. No
session is created when the set is refused. The catalog is recorded
trimmed.

The set is recorded as `session.start`'s `components` (`docs/schema.md`),
so it holds after a restart and for a fork. `None` records nothing and
the session offers what its preset lists, as before.

## What the model is offered

`components::offered(preset, app)`: of the names the preset lists in
`[display] tools` and `[ask] tools`, those the app's set also has, in the
preset's order. A name only the app has is not offered: the preset is
the ceiling. An empty list offers none of that kind. Everything else
holds as before: the capability gate (`display_capable`), a model that
does not call tools, `enabled = false`, and an ask tool is offered only
once the app registers it. The set is applied again whenever the offer is
recomputed (the model changes, the app registers tools).

The catalog is the last section of `system(preset)` before the skill
catalog, separated by a blank line, while the session offers at least one
display or ask tool. When none is offered (the set or the preset offers
none, the profile is `low`, the model is the smallest or calls no tools),
the catalog is left out: it would describe components the model cannot
call. The text is the app's.

The rules on asking live in the chat preset's tools section (version 9),
since they hold for `ask_user` too, which every model is offered: ask
only when the answer is needed to continue, put related questions in one
ask and never beside another tool call, offer two to four options and no
"other" one, and never ask for permission or confirmation, which is the
app's to ask.

## The turn rule

Whatever the model calls, a turn draws at most 3 show components
(`SHOWS_PER_TURN`) and puts at most 2 asks to the person
(`ASKS_PER_TURN`). `components::pick(kind, used)` says whether a call
goes on; the loop checks it before it validates the input.

| Call | Counted as used | Over the limit |
| --- | --- | --- |
| Display | A result with `display` `shown` or `fallback`; a `retry` is not | `error` `display.limit`, "This turn already shows 3 components, so this one is shown as its text. Say the rest in words.", `display` `fallback`: the kit shows the call's `fallback_text`. A call with no `fallback_text` that is a string and not blank (or not JSON) gets "This turn already shows 3 components, and this call has no fallback_text, so nothing of it is shown. Say it in words." and no `display`: nothing is drawn |
| Ask widget | Every ask call that reached the app, however it ended: answered, skipped, moved on, unreadable, an error from the app, timed out while the app was gone, cancelled. The loop's own refusals and denials before it is sent (`tool.too_many`, `tool.unknown`, `tool.input`, `ask.invalid`, `ask.limit`, a denial; no duration) are not | `error` `ask.limit`, "Ask in words instead.", at once; the call never reaches the app |

Asks run one at a time, also when the model calls several in one step:
each opens once the one before it has its result, so the limit is checked
with every earlier ask counted. `ask_user` is never limited. The count
starts again with every turn. The
turn goes on in every case, and a refused ask leaves the model to ask in
words.

A preset may tighten both limits: `[display] max_per_turn` (1 to 3) and
`[ask] max_per_turn` (1 to 2); a larger or smaller value is a preset
error. `Config::turn_limits` gives the ones a session uses, and the text
over a tighter limit says its number ("This turn already shows 1
component, ..."; `components::shown_as_text(n)`, `not_shown(n)`).

## Caps on what a preset lists

An interactive preset lists at most 5 display tools and at most 5 ask
tools (`docs/presets.md`); the ask cap was 4.

## The widget tier

A spec is `core` or in the widget tier (`display::Tier`). Core widgets
are listed in `[display] tools` and `[ask] tools` and offered on every
step. Widgets of the tier are listed in `[display] found` and `[ask]
found` (each list takes only its own tier; the preset check refuses the
other) and are offered one at a time, on demand:

- While the session can find any (the `found` lists, narrowed by the
  app's set as above, under the same gate, and for an ask only once the
  app registered it), every step offers `find_widget` last, with input
  `{"name": one of them}`.
- A `find_widget` call for one of them ends ok ("show_cards is available
  now: call it in your next step."); from the next step that widget is
  offered after `find_widget`, for the rest of the turn. Another
  `find_widget` call puts its widget in place of the first. Any other
  name ends with `widget.unknown` and the names it may find. The call
  needs no approval and reaches no app.
- Before it is found, or in a later turn, a call to a widget of the tier
  is `tool.unknown`, as for any tool not offered.
- What is found is read from the turn's log, so replay and a resumed
  session offer the same tools.

Each widget of the tier takes at most `WIDGET_BYTES` (2048) as offered,
its own allowance apart from the kit specs'. This revision's tier:
`show_cards` (3 to 8 similar items; action `pick` with `{"index"}`),
`show_recommendation` (one suggested option and its reason; action
`accept`) and `ask_review` (a draft to approve, edit or reject; answer
`{"decision": "approve" | "edit" | "reject", "text"?}`). No built-in
preset names them yet.

## Gates: typed confirmation and batch approvals

`approval.request` gains two optional fields (`docs/schema.md`):

- `confirm`: `typed` when the call cannot be undone (its access says
  `reversible: false`) and no grant allows it without asking (the grant
  check said "ask first"); the app then asks the person to type the
  confirmation. Absent means a click. A call with no access (a tool with
  no scope, a connected tool that declares no `reversible`) is a click.
  `harness_policy::confirm`.
- `calls`: a batch. For an app that set `batch`, a call that policy asks
  about and the calls right after it in the step to the same tool, still
  waiting, within the step's limit, whose input passes the guard and that
  policy asks about under the same rule, are asked once: one request, its
  `call` the first, `calls` all of them (2 to `BATCH_MAX`, 16), summary
  "3 calls to send_email". One decision, with one user-action token,
  covers them all. Allowed, they still run one at a time in the step's
  order, and each is judged again right before it runs: it goes ahead if
  policy would ask under the same rule or not ask at all, and is judged
  as a new call otherwise. Denied, timed out or cancelled, every call of
  the batch ends as the first does, with one `approval.decision`. Kit
  calls are never batched: each resolves what it touches as the files
  are when it runs. Nor are memory changes: each is checked against the
  memory written before it.

## Answers and component actions need a person

A user-action token (`docs/host-api.md`) now covers four targets
(`user_actions::Target`): an approval, a question, an ask call's answer
(`Result`) and an action on a shown component (`Action`).

- `client_tool_result(caller, session, call, outcome, token)`: an ask
  call's ok result that carries values needs a token minted for that call
  while it is open (`MemoryHost::result_action`); without one it is
  `MissingUserAction` and the call stays open. A result for a call that
  is closed, or not recorded yet, is late: dropped and audited
  (`tool.result.late`), with no token asked for. A result whose every
  block is `{"answered": false, ...}` with no `values`, an error such as
  `ask.unreadable` and any other client tool's result need none.
- A component action is a new user turn: the sentence the person would
  have typed, and one `json` block `{"component", "call", "action",
  "values"}`, with `Input.user_action` minted for that call
  (`MemoryHost::component_action`). The host takes it only for a display
  call of this session that was shown, under that component's name, an
  action its spec lists (`DisplaySpec::actions`) and values its schema
  accepts (`display::validate_action`; for `pick`, a card that exists);
  `InvalidInput` otherwise, and at most one action a message. A
  component takes one action: once the host takes it (before the loop
  records it, if a turn is running), it is frozen and no token is good
  for it; of two sent at once, one is taken. An action the session
  refuses (it failed) does not freeze it. A component drawn as its text
  or not drawn (`fallback`, or a limit) takes none. A `json` block with no `action` key is not an action.
- `ScopeResolver::verify_action(caller, token, session, target)` checks
  any target. Its default asks `verify_user_action` or
  `verify_answer_action` and refuses the two new kinds, so a resolver
  that does not implement it lets no answer with values and no action
  through. `user_actions::contract` runs every check for all four kinds,
  and checks that no kind's token acts on another.

## Streaming a call

- `ModelEvent::ToolInput { index, tool, text }`: a fragment of the
  step's call number `index` while the model writes it. The call's id is
  minted at its first fragment and the call is recorded under it when its
  `ToolCall` comes (a different tool at that place gets a new id; a
  retried reply mints new ones).
- Show and ask calls stream their input as `tool_input` deltas that name
  `call` and `tool`; `block` is the call's place in the step. Nothing is
  recorded from a fragment and nothing acts on one: the recorded call is
  the truth, and the kit draws from it once it lands.
- `Host::tool_output(caller, session, call, text)` publishes a running
  call's output as a `tool_output` delta: from the owning app for its
  client call, from the shell for any other. A call that is not running
  is `NotFound`. Never stored.
- A resumed session mints ids after the highest one recorded. An id
  named only on the live channel, for an attempt that failed, may be
  given again after a restart: the live channel is not kept either, so a
  client drops partial input when it subscribes again.

## Tests

- `harness-core` `src/components_tests.rs`: the checks, the offer and the
  turn rule.
- `harness-loop` `tests/selection.rs`: the selection test set, one case
  per rule, driven through the loop.
- `harness-loop` `tests/turn_limits.rs`: the limits' edges: an ask that
  timed out or failed at the app still uses its slot, three asks in one
  step open one at a time, and a display call over the limit with no text.
- `harness-host` `tests/components.rs`: creation, refusals, the catalog
  in the system text, restart and fork.
- `harness-loop` `tests/widgets.rs`, `harness-preset` `tests/widgets.rs`:
  the widget tier and the preset's limits.
- `harness-loop` `tests/gates.rs`, `harness-host` `tests/gates.rs`: typed
  confirmation and batch approvals.
- `harness-host` `tests/action_tokens.rs`, `tests/component_actions.rs`
  and `user_actions::contract`: tokens on answers and actions.
- `harness-loop` `tests/streaming.rs`, `harness-host` `tests/streaming.rs`:
  input fragments, early ids and live output.
- `harness-testkit` `tests/components.rs`: the fixture against the turn
  rule, the validators and the schema's bounds.

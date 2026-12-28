# Ask widgets

An ask widget is a tool the model calls to ask the person something
through a component: a short form, a few quick decisions, a time slot, a
period, an amount. It is a client tool. The host validates the input and
records the call; the owning app shows the component; the person's answer
comes back as the call's result. This page is the harness side of "Ask
widgets: spec v1".

Code: `harness_core::ask` (specs, validator), `harness-preset` (`[ask]`),
`harness-loop` (`src/ask.rs`, `Config::offer_asks`), the `asks` fixture.

`ask_user` is not an ask widget. It stays an engine tool, listed in
`[tools] allow`, raising a `question` answered by an `answer`, on every
model. A message the person sends while its question is open closes
the question: an `answer` by the host, `skipped` with `reason: moved_on`
(revision 7), and the call's result says the person wrote instead. The
turn goes on without an answer; the message then has its own turn, as
for an ask widget left with `moved_on`.

Three rules hold everywhere: an ask never decides an approval; nothing
answers for the person; an answer that cannot be read is no answer.

## The specs

`AskSpec { name, description, schema, answer, since_revision, tier,
actions, offer }`, in `ASK_SPECS` (no ask has actions); `ask_spec(name)` finds one; `ask_tool_spec(&AskSpec)` is the
`ToolSpec` an app registers: kind `client`, no effects, serial, so the
person never faces two cards at once.

What the model is offered is the short schema `offer`
(`<tool>.offer.v1.json`, revision 10): the properties the model needs,
with a short description where one helps. The strict `schema` below
still checks every call, so an optional property the offer leaves out
(`description`, `submit_label`, `detail`, a field's `required` and
`placeholder`) is still accepted. `ask_review` is offered with its
strict schema.

Each input schema is a file in `crates/harness-core/schema/ask/`, named
`<tool>.v<major>.json`, under the display schemas' rules: an object with
`additionalProperties: false`, every array and string bounded, the same
schema subset (`docs/display.md`). There is no `fallback_text`: a question
that cannot be shown is asked in words.

| Tool | Input | Answer `values` |
| --- | --- | --- |
| `ask_form` | `title` (1 to 80), `fields` (1 to 6 of `name`, `label`, `kind`, optional `options` of at most 8, `required`, `placeholder`); optional `description`, `submit_label`. `kind` is `text`, `email`, `number`, `note`, `select`, `choice` or `checkbox`; there is no secret kind. | field name to text or true/false |
| `ask_decisions` | `decisions`: 1 to 5 of `id`, `title`, `primary`, `secondary` (labels of at most 24 characters), optional `detail` | decision id to `primary` or `secondary` |
| `ask_time_slot` | `label`, `first_hour` and `last_hour` (0 to 23), `step_minutes` (15, 30 or 60), `length_minutes`, `booked_minutes` (starts already taken) | `start_minutes`, after midnight |
| `ask_period` | `label`, `today` (YYYY-MM-DD); optional `earliest`, `latest` | `start`, `end` (YYYY-MM-DD) |
| `ask_amount` | `label`, `min`, `max`, `step`, `decimals` (0 to 4), `unit`, `unit_position` (`before`, `after`) | `value` |

Rules beyond the schemas:

- `ask_form`: field names are unique; `options` only and always (at least
  one) for `select` and `choice`.
- `ask_decisions`: ids are unique, since the answer is keyed by id.
- `ask_period`: `today`, `earliest` and `latest` are real calendar dates
  written YYYY-MM-DD (`2026-02-29` and `11/29/2026` are refused), and
  `earliest` is not after `latest`. The same day for both is allowed.
- `ask_time_slot`: `first_hour` is not after `last_hour`; equal hours are
  allowed.
- `ask_amount`: `min` is not above `max` (equal is allowed), and `step`
  is above 0.

`booked_minutes` holds start times in minutes after midnight, the unit of
the answer's `start_minutes`, each within the day (0 to 1439): 9:30 is
570, not 9. `first_hour` and `last_hour` are hours; the slots offered run
from `first_hour` times 60 in steps of `step_minutes`, and a slot whose
start is in `booked_minutes` is shown as taken. A value need not sit on
the step or between the two hours; one that matches no slot marks none.

A whole number may be written as a decimal (`15.0` is `15`). Anything else
a schema lets through is the app's to show as a plain card.

`ask::validate(name, input)` is pure and deterministic and uses the
display validator. A refusal is an `AskError` whose reason names the tool,
the field and the rule, such as
`ask_form: fields[0] is a select and needs options.`

`ask_review` is in the widget tier (`docs/components.md`), offered only
once the model finds it: input `title` (1 to 80), `draft` (1 to 4000),
optional `purpose` (120); answer `values` `decision` (`approve`, `edit`
or `reject`) and, for an edit, `text` (1 to 4000). A preset lists it in
`[ask] found`, not `[ask] tools`.

## Answers

An answer that carries values is the person's: the app sends it with a
user-action token for the call (`client_tool_result`, `docs/components.md`).
One whose every block has `answered: false` and no `values`, or an
error, needs none.

The answer is one JSON text block in the tool result. Each spec's `answer`
schema is `<tool>.answer.v<major>.json`, and all share one envelope:

```
{"answered": true, "values": {...}}
{"answered": false, "reason": "skipped"}
{"answered": false, "reason": "moved_on"}
```

`skipped`: the person chose Skip. `moved_on`: the person sent a new message
instead. Both are `ok` results. An answer the app cannot read comes back as
an error with code `ask.unreadable`. `ask::validate_answer(name, answer)`
checks an answer against its schema and the envelope (`values` only and
always when `answered` is true); it is for the app and for tests. The loop
records what the app returns as it is. The `values` of `ask_form` and
`ask_decisions` are open objects, their keys coming from the call, so any
value under any key passes there.

The plain card. When the app cannot show a known ask's component it shows
a plain card and returns what the person typed as
`{"answered": true, "values": {"text": "..."}}`. So when `answered` is
true, the `values` of `ask_time_slot`, `ask_period` and `ask_amount` hold
either the typed answer, whole (`start_minutes`; `start` and `end`;
`value`), or `text` (1 to 2000 characters): never neither, and never
both. Both is refused because nothing says which of the two the person
meant. The schemas list every field as optional, the subset having no way
to say "one or the other"; `validate_answer` holds the rule.

## Offering

A preset lists the ask tools a session may register in `[ask] tools` (see
`docs/presets.md`). An unknown name is an error, a duplicate warns, and
more than 5 in an interactive preset is an error. `enabled = false` offers
none, whatever the app registers. The `chat` preset (version 9) lists
`ask_form`, `ask_decisions`, `ask_time_slot` and `ask_period`; `ask_amount`
is kept for the assistant panels.

The app registers its ask tools as client tools, from `ask_tool_spec`
(`tools.register_client`). Of those, the loop keeps the names the preset
lists, in the preset's order, after the other tools and before the display
tools, and only when `display_capable(profile, model)` holds: the gate
display tools use (`docs/display.md`), including none for a model that
does not call tools. An ask tool that is registered but not kept is not a
tool of the session. A kept one is offered and run as `ask_tool_spec`
gives it, whatever the app registered under that name: the model sees the
description and schema that are enforced, and the tool is serial with no
effects. The set is recomputed when the session starts, when
the model changes and when the app registers tools. `[tools] client =
false` removes them with every other client tool. When the app offered a
set of components at creation, only the ask tools in that set are kept,
and a turn puts at most 2 asks to the person (`docs/components.md`).

## `ask_user`

`ask_user` is an engine tool, not a widget (`harness_core::ask::user`).
`prompt` is trimmed, 1 to 500 characters; `options` are absent, or 2 to
5 strings of 1 to 80 characters (an `{id, label}` object recorded before
revision 10 is read by its label); choice ids are `1` to `n`.
`free_text` is true unless the input says false and options are given.
Errors are `tool.input`. A skipped question ends its call ok with
`The person skipped this question.`; after two skipped `ask_user`
questions in one turn a further call ends at once with `ask.dismissed`
(`The person skipped two questions in this turn. Go on without
asking.`) and no question event. Helpers are offered no ask tool.

## The loop

An ask call is recorded, then validated before anything else:

| Input | Result |
| --- | --- |
| valid | none yet: the call goes to the app and stays open |
| invalid, first time for this tool in the turn | `error` `ask.invalid`, the reason |
| invalid again in the same turn | `error` `ask.invalid`, `Ask in words instead.` |

Input that is not JSON counts as invalid. A refused call never reaches the
app and has no `duration_ms`. The retry is per tool per turn.

A valid call is a client call like any other: policy sees a tool with no
effects, and the call is open until the app returns its result. While the
app is connected it has no deadline. When the app goes away the session is
`awaiting_client` with a deadline of `policy.client_timeout_ms`; when it
comes back the deadline clears and the ask is still open; at the deadline
the call ends as a `timeout` with code `client.gone`. The `chat` preset
sets `client_timeout_ms = 600000`, so closing and reopening the window
keeps the question; the default stays 60000. Other client calls must
also be answered within `client_timeout_ms` of being sent while the app
is connected, or they end as a `timeout` with code `client.timeout`; an
ask has no such limit, because it waits on the person.

## Versioning

The contract change is the spec set alone: no event type, tool kind or
wire call was added, and the schema revision stays 1 (`docs/schema.md`).
Each spec records the revision it belongs to (`since_revision`, 1). After
the v1 freeze a spec changes only additively; a breaking change is a new
tool name. A reader that does not know an ask tool shows a generic block.

## Fixture

`fixtures/asks.jsonl` (built by `cargo xtask fixtures`), one Chat session:

1. `ask_user` four ways: a single pick, a multiple pick, text only, skipped.
2. `ask_form`; `ask_period` and `ask_time_slot` in one step, answered one
   after the other; `ask_decisions`. All answered.
3. A malformed `ask_form`, the reason, the corrected call; the person skips.
4. An `ask_form` malformed twice: `Ask in words instead.`, and the model
   asks in words.
5. An `ask_period` open when the app disconnects, answered after it is back.
6. An `ask_decisions` whose app stays away: a timeout.
7. An `ask_form` left for a new message: `moved_on`.
8. That message's turn, and an `ask_time_slot` whose answer is unreadable.

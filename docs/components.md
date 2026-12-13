# Components a session is offered

An app draws two kinds of UI component the model asks for by calling a
tool: **show** components (display widgets, `docs/display.md`) and
**ask** components (ask widgets, `docs/ask.md`). The harness never learns
how a component looks or where it sits on screen. It decides three
things: which components the model is offered, what the model reads about
them, and how many it may use in one turn.

Code: `harness_core::components` (the set, its checks, the offer and the
turn rule), `harness-loop` (`Config::with_components`, `src/display.rs`,
`src/ask.rs`), `harness-host` (`CreateOptions.components`), the
`components` fixture.

## The set an app offers

`CreateOptions.components: Option<Components>` on `create_session`:

| Field | What |
| --- | --- |
| `show` | Display widget names the app can draw, at most 5 (`MAX_SHOWS`). |
| `ask` | Ask widget names the app can draw, at most 5 (`MAX_ASKS`). `ask_user` is not one: it is an engine tool the preset lists, offered on every model. |
| `catalog` | Optional text telling the model when to use each component, at most 4096 bytes (`CATALOG_MAX`), plain text (no control character but newline and tab). From a first-party app only. |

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

## Caps on what a preset lists

An interactive preset lists at most 5 display tools and at most 5 ask
tools (`docs/presets.md`); the ask cap was 4.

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
- `harness-testkit` `tests/components.rs`: the fixture against the turn
  rule, the validators and the schema's bounds.

# Senses

What the harness may hear, and where it may type, on the person's
computer. `harness-senses` holds two traits an engine implements, a fake
of each for tests, and a contract suite every implementation passes. The
harness only ever sees text: sound never crosses these traits.

| Trait | What it is | Fake | Suite |
| --- | --- | --- | --- |
| `Listener` | Speech from the microphone or the computer, as text | `ScriptedListener` | `listener::contract` |
| `TextSink` | Text put where the person is typing | `ScriptedSink` | `sink::contract` |

The engine registers both with the host as one kit,
`SensesKit::new(listener, sink)`. `docs/captures.md` says what the host
does with them.

An engine's own test gives the suite a `Bench` and calls `run`.

## A listener promises

- One capture at a time. A second `start` is refused with `capture.busy`.
  A capture holds the device until its `Ended` is read, also while it is
  stopping.
- Dropping the stream cancels the capture and frees the device.
- The stream ends with exactly one `Ended`, and it is the last item.
- A source's finals come in the order they were said, with times from the
  start of the capture.
- `stop` loses nothing already said: it is transcribed, then
  `Ended(Stopped)`.
- `cancel` gives no final after it, only `Ended(Cancelled)`. That holds
  for a capture that is already stopping: let go of the key, then Escape,
  and nothing is typed.
- A role that `roles` does not list is refused with `speech.no_model`.
- Sound that was dropped is reported as `Lost`, never passed over.
- `forget` cancels the captures of those sessions and keeps nothing.

`Term` carries the person's own words for a recogniser that takes hints.
The harness applies them to the text either way (`docs/dictation.md`).

The suite cannot make a device fail, so an engine tests by itself: `Lost`
for dropped sound, no `Partial` that was not asked for, levels from 0 to
100 and at most ten a second, finals from the asked sources only, nothing
left listening when the `start` future is dropped, and what was heard
before a failure still given before `Ended(Failed)`.

## A sink promises

- `focus` says which app and field text would go to, whether the field is
  a password, and the app's writing style. Code editors and apps that run
  commands are `Style::Literal`; the list of apps is the engine's. It
  answers also where `insert` would refuse.
- `insert` puts the text there whole. When it refuses or fails, nothing is
  typed; when part of the text may be there it answers
  `typing.unfinished`, and nobody tries again.
- It never presses a key that sends or runs something, also for text with
  a line break.
- It types only into the focus it was given. If the person has moved to
  another app or field, it refuses with `typing.moved`.
- It refuses a password field, a protected app, a place with no text field,
  and a line break or control character for a `Style::Literal` app.

An engine tests by itself that `typing.failed` leaves nothing typed, and
that text cut off part way is `typing.unfinished`.

Error codes are in `harness_core::senses::errors`.

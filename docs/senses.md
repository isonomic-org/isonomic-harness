# Senses

What the harness may hear, and where it may type, on the person's
computer. `harness-senses` holds two traits an engine implements, a fake
of each for tests, and a contract suite every implementation passes. The
harness only ever sees text: sound never crosses these traits.

| Trait | What it is | Fake | Suite |
| --- | --- | --- | --- |
| `Listener` | Speech from the microphone or the computer, as text | `ScriptedListener` | `listener::contract` |
| `TextSink` | Text put where the person is typing | `ScriptedSink` | `sink::contract` |

An engine's own test gives the suite a `Bench` and calls `run`.

## A listener promises

- One capture at a time. A second `start` is refused with `capture.busy`.
- The stream ends with exactly one `Ended`, and it is the last item.
- A source's finals come in the order they were said, with times from the
  start of the capture.
- `stop` loses nothing already said: it is transcribed, then
  `Ended(Stopped)`.
- `cancel` gives no final after it, only `Ended(Cancelled)`.
- Sound that was dropped is reported as `Lost`, never passed over.
- `forget` cancels the captures of those sessions and keeps nothing.

`Term` carries the person's own words for a recogniser that takes hints.
The harness applies them to the text either way (`docs/dictation.md`).

## A sink promises

- `focus` says which app and field text would go to, whether the field is
  a password, and the app's writing style. An app that runs commands is
  `Style::Literal`; the list of apps is the engine's.
- `insert` puts the text there whole, or types nothing at all. It never
  sends Return or any other key.
- It types only into the focus it was given. If the person has moved to
  another app or field, it refuses with `typing.moved`.
- It refuses a password field, a protected app, a place with no text field,
  and a line break for an app that runs commands.

Error codes are in `harness_core::senses::errors`.

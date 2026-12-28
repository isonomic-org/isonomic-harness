# Senses

What the harness may hear, and where it may type, on the person's
computer. `harness-senses` holds the traits an engine implements, a fake
of each for tests, and a contract suite every implementation passes. The
harness only ever sees text: sound never crosses these traits.

| Trait | What it is | Fake | Suite |
| --- | --- | --- | --- |
| `Listener` | Speech from the microphone or the computer, as text | `ScriptedListener` | `listener::contract`, 24 cases |
| `dictation::sink::TextSink` | Text put where the person is typing, in any app | `ScriptedSink` | `sink::contract`, 16 cases |
| `dictation::keys::KeyPort` | The dictation keys, with the events' own times | `ScriptedKeys` | `keys::contract`, 5 cases |

The fakes keep their own clock: a test moves it, and nothing waits.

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

- `focus` says which app and field text would go to, whether the field
  is secure, whether the app is protected, a name for the place that is
  good until the focus moves, and one character on either side of the
  cursor where it can read them. Those two characters only fit the text
  (`docs/dictation.md`); they are never logged.
- `insert` types only while the focus is still the one it was given;
  else `typing.moved`. It refuses a secure field, a protected app and a
  place with no text field before any method runs, and a line break in a
  code app. Nothing brings an app to the front.
- Methods are tried in order: writing the field's selected text, a paste,
  key strokes. The first that works is remembered for the app (at most
  500 apps). A method sent but not confirmed ends the ladder: the text
  may be there, and nobody tries again.
- A paste restores the person's clipboard unless someone changed it
  since; the clipboard's text is never logged.
- It never presses a key that sends or runs something: a line feed is
  Shift+Return, never a bare Return.
- One insert at a time; up to 4 wait in order, a fifth is `typing.busy`.
  When part of the text may be there it answers `typing.unfinished`.
- `copy` puts the text on the clipboard as an ordinary entry; `forget`
  drops what waits for ended sessions.

## Keys promise

- Edges carry the key event's own time; a hold, a tap, a double tap and
  a lock are judged from those times, never from when they were read.
- A chord the system refuses keeps the old set. Under secure keyboard
  entry a key that cannot be heard says so (`key_blocked`) instead of
  starting.

Error codes are in `harness_core::senses::errors`.

# Captures

A capture is a recording a person starts: speech to be typed, a spoken
message, a meeting. The log holds its text, never its sound.

Schema revision 3 (`docs/schema.md` has each payload) adds:

- The events `capture.start`, `transcript`, `capture.end` and
  `capture.delivered` (`harness_core::capture`).
- The scope kinds `audio` and `typing`, for grants on the microphone and on
  typing into other apps.

## Rules of the log

- The four carry no `turn` and no `step`. They may stand anywhere after
  `session.start`, also inside a turn, and several captures may overlap.
- They are never model history, and change no request.
- `n` counts in log order. With two sources, times may go back from one
  segment to the next. `speech_ms` and `lost_ms` are added up over all
  sources, so they can be more than `duration_ms`.
- `capture.end` comes after the capture's last `transcript`.
- A dictation that ended `stopped` or `limit` has exactly one
  `capture.delivered`, also when nothing was typed; no other capture has
  one.
- `outcome` `unknown` (revisions before 15) and `unconfirmed` mean that
  all or part of the text may be there: an app does not offer it as "not
  typed". So does `refused` with `typing.unfinished`.
- When the engine stopped first, what is missing is written as the session
  is next read, with the code `capture.interrupted`: `capture.end` with
  `failed`, its `duration_ms` the greatest `end_ms` of its segments (0 with
  none), and no delivery; or, after a `capture.end`, `capture.delivered`:
  `empty` when nothing was said, else `kept`, with the text that the
  rules (`polish` `rules`) make of the segments, since no event holds it.

## What is kept

- Segments are written as they are heard. A capture that breaks or is
  thrown away keeps those already in the log, until the session is purged.
  A dictation thrown away is typed nowhere.
- A dictation does not start while a password field has the keyboard.
  When the person moves to one while they speak, nothing is typed there,
  but what they said is in the log. The person can remove a dictation's
  text from the log (`Host::redact_capture`, `docs/host-api-senses.md`).
- `text` on `capture.delivered` is there for the person to copy. It is
  absent when there was none, or when it is withheld.

## Starting one

`Host::start_capture(caller, session, spec, user_action)` answers with the
capture's id once it listens. All of this must hold, else it answers
`HostError::Capture` with the code, and the log does not change:

| Condition | Code |
| --- | --- |
| The host has a senses kit (with no sink a dictation's text is kept, not typed) | `senses.unavailable` |
| The session is interactive | `capture.class` |
| The caller is the owning first-party app, or the shell | `capture.caller` |
| The preset's `[capture] kinds` names the kind, and the sources fit it: the microphone for a dictation or a spoken message; the computer's sound, or both, for a meeting | `capture.preset` |
| The app's grants allow reading each source (`audio`: `mic`, `system`) and, for a dictation, writing on `typing`: `cursor`. "Ask first" does not count | `capture.not_granted` |
| No other capture listens, in any session | `capture.busy` |
| A user-action token for this session, this kind and exactly these sources (`Target::Capture`), used once, at most 10 seconds old | `MissingUserAction` |
| The machine has the speech model | `speech.no_model` |
| For a dictation: no password field has the keyboard | `typing.secure_field` |
| The session is not archived, and the engine is not stopping | `capture.interrupted` |

The token is checked after the conditions above it, so a refusal for one of
them does not spend it. `capture.start` is in the log before anything
listens. A listener that then fails to start, or has not within 30 seconds,
leaves a `capture.end` with its error, and the call answers with the same
error. `capture.interrupted`: it was thrown away, or its session ended,
before it listened.

A `ScopeResolver` that does not implement `verify_action` refuses every
capture.

## While it runs

*Listening*, then *draining* once it was stopped (what was already said is
still written down), then *ended* (`capture.end`). A dictation that ended
`stopped` or `limit` goes on: *finishing* while its text is typed, then
done.

- `Host::stop_capture(caller, session, capture, StopInput {notes,
  discard})` needs no token. With `discard` nothing more is written down
  or typed, also after a first
  stop, until the text is being typed. After `capture.end`, its
  `capture.delivered` is then `cancelled`, without the text. Once the
  text is being typed a discard is too late and is ignored.
  `capture.unknown`: nothing to stop, or too late.
- After a stop, a listener has as long as it had listened, at least 2 and
  at most 20 minutes, to finish. Then it is cut off, whatever it still
  hears: `failed`, with `speech.failed`. Typing that does not answer for 30 seconds is
  `refused` with `typing.unfinished`.
- A microphone that gives no sound within 2 seconds of the start fails
  the capture (`senses.unavailable`). 30 seconds of silence stop a
  dictation or a spoken message (`limit`).
- A dictation stopped within 300 ms of its start is thrown away.
- Where the text goes is read at the start and at the stop; the preset's
  `[capture] target` says which. The text is cleaned up for that app
  (`docs/dictation.md`) and typed there or nowhere.
- Levels, words so far and phases come as `Update::Capture`, live only.
  `Host::list_captures` lists what runs.
- The grants, the microphone's too, are checked again before each segment
  is written, every watchdog tick, and before typing. One that is gone ends the capture
  (`revoked`); before typing, the text is `refused`.
- A dictation lasts 5 minutes unless the preset says otherwise, 20 at
  most; a spoken message 2 minutes; a meeting 4 hours at most. Then it ends with `limit`, and a dictation is typed.
- Archiving the session, an engine stop and a failed session end its
  captures (`failed`). A purge ends them and deletes them.
- A turn and a capture in the same session never wait for each other.
- The activity list holds each start and end, never the text.

## Sound and meetings (revision 14)

- What could not be heard is written as `capture.gap`, merged and in
  time order: sound lost or not yet transcribed (`lost`), a pause
  (`paused`), the computer asleep (`slept`). A dictation or a spoken
  message that slept is cancelled; a meeting that slept longer than it
  may is ended (`limit`).
- A meeting can be paused and resumed (`Host::pause_capture`,
  `Host::resume_capture`; resuming needs a fresh user-action token,
  `Target::Resume`). While paused nothing is written down and the words
  so far are cleared. A pause that lasts too long ends it.
- Nothing listens unseen: the mark a person sees (`Indicator`) is set as
  the capture starts and changed as it pauses; a mark that cannot be
  shown ends the capture with `senses.unavailable`. It is cleared at
  `capture.end`.
- Starting a capture stops whatever is being read aloud first.
- A meeting stopped with `notes` (at most 20,000 characters) or ended
  by its limit becomes a turn of its own (`turn.start` cause `capture`,
  `fresh`): the transcript, rendered with times, is the turn's text,
  marked private and untrusted. In requests it is framed as outside
  content (`transcript`); the log keeps it as it was. `finish_capture`
  asks for that turn again when it was not made; `cancel_capture` throws
  a capture away.
- What other people said, and the computer's sound, is outside content:
  characters that do not show are dropped before the text is escaped.
  Nothing is done because of something overheard alone.

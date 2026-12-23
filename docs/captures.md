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
- `outcome` `unknown` means that all or part of the text may be there: an
  app does not offer it as "not typed".
- When the engine stopped first, what is missing is written as the session
  is next read, with the code `capture.interrupted`: `capture.end` with
  `failed`, its `duration_ms` the end of the last segment, and no delivery;
  or, after a `capture.end`, `capture.delivered` with `unknown`.

## What is kept

- Segments are written as they are heard. A capture that breaks or is
  thrown away keeps those already in the log, until the session is purged.
  A dictation thrown away is typed nowhere.
- A dictation does not start while a password field has the keyboard, so a
  spoken password is not recorded.
- `text` on `capture.delivered` is there for the person to copy. It is
  absent when there was none, or when it is withheld.

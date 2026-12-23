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
- `capture.end` comes after the capture's last `transcript`. When the engine
  stopped first, it is written as the session is next read: `failed`, with
  the code `capture.interrupted`.
- A dictation that ended `stopped` or `limit` has exactly one
  `capture.delivered`, also when nothing was typed; no other capture has
  one. `text` is there for the person to copy.

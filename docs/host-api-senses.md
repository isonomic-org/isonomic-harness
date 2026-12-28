# harness-host API: the senses

The calls of the screen, of captures and of dictation. The screen's are
in `kits-computer.md` and `screen.md`; what a capture is and how it runs
is in `captures.md`; what dictation does, in plain words, is in
`dictation.md`.

## Captures

| Call | Signature | Meaning |
| --- | --- | --- |
| `start_capture` | `(caller, session, CaptureSpec, &UserActionToken) -> CaptureId` | Start one (`captures.md`). `spec.dictation` (a `DictationSpec`) is checked: `capture.replacements`, `capture.styles`, `capture.options` (given for a kind other than dictation or voice input). It is never logged. For a dictation the focus is read once the start succeeded, and again at the stop |
| `stop_capture` | `(caller, session, capture, StopInput) -> ()` | Stop it. `discard: true` while a dictation's finish runs is a cancel: its delivery is `cancelled`. Once its text was handed over to be typed it is too late and is ignored |
| `list_captures` | unchanged | What runs |

## Dictation

| Call | Signature | Meaning |
| --- | --- | --- |
| `list_dictations` | `(caller, DictationFilter) -> Page<DictationEntry>` | The dictations of the caller's sessions, newest first; the shell sees every app's. Filter: `sessions`, `since`, `until`, `text` (any case, in the text typed), `cursor`, `limit` (0 is 50, at most 500). Naming a session of another app is `capture.caller` |
| `redeliver_capture` | `(caller, session, capture, &UserActionToken) -> CaptureDelivered` | Paste last: type a finished dictation's text again at the current focus. The token is of `Target::Redeliver {capture}`, minted by the person's press; the typing grant is checked again; the focus rules are those of a first delivery. Appends a second `capture.delivered` with `redelivery` set. Refused for an unknown capture (`capture.unknown`), while another recording runs (`capture.busy`), for one still being finished (`capture.running`), one cancelled, failed or removed (`capture.cancelled`), one with no text (`capture.nothing`), and once the preset's `redeliver_ms` passed since its first delivery (`capture.too_old`) |
| `lock_capture` | `(caller, session, capture) -> ()` | The key locked a running dictation hands-free; its phase is `locked` |
| `redact_capture` | `(caller, session, capture) -> ()` | Remove one dictation's text: `capture.redacted` is appended, then its `transcript` events, its `capture.delivered` events and its clean-up turn are written over without their text (`SessionStore::replace`). Times, app and outcome stay; the row says `redacted`. Refused while the session runs a turn or a capture, and by a store that cannot write over events: `capture.no_redact` |
| `capture_text` | `(caller, session, capture, FitContext) -> String` | The text of an ended voice input or dictation, shaped by the rules and fitted to the composer's draft around its span. Nothing is typed |

`DictationEntry` is `{session, row}`; `row` is
`harness_log::capture::DictationRow`: `capture`, `started_at`,
`ended_at`, `duration_ms`, the newest `delivered` (redeliveries
included), `delivered_at` (the first), `redacted`.

## What the engine gives

| Item | Meaning |
| --- | --- |
| `SensesKit::new(listener, sink)` | The sink, a `TextSink`, types into the focused field of any app (`senses.md`). With none a dictation still runs; its text is kept, outcome `kept` with `senses.unavailable` |
| `TextSink` | `focus`, `insert`, `copy`, `forget`. The host reads the focus, refuses a secure field, a protected app or no field, and types only into the app and field read; a focus that moved is `typing.moved`. A read that takes over 2 s counts as failed |
| `ModelCaps.read_mtps`, `write_mtps` | Measured rates in thousandths of a token a second. With both known, `polish = "auto"` cleans up by the model when the estimate is at most 1,500 ms |
| `SessionStore::replace` | Write events over stored ones of the same `seq`, type and session, all or nothing. The default refuses; `MemoryStore` writes |
| `Target::Redeliver {capture}` | The token of paste last, for 10 s like a capture's |

## Audit

Kind `capture.delivered`: the outcome, the method and the count of
characters, as `inserted by paste, 33 characters`. Never the text, the
app or the field.

## SDK wire

| Method or field | Meaning |
| --- | --- |
| `dictation.list {filter}` returns a page of `{session, row}` | `list_dictations` |
| `capture.redeliver {session, capture, token}` returns the delivery | `redeliver_capture` |
| `capture.lock`, `capture.redact`, `capture.text {context}` | The calls above |
| `capture.start` `spec.dictation` | `DictationSpec`; never logged |
| Update `capture`: `remaining_s`, `notice`, phases `starting`, `locked` | Live only |
| Event types `capture.delivered`, `capture.redacted` | Durable |

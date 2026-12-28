# Dictation

A person holds a key, speaks, and lets go: what they said is typed into
the app and field they chose, in any app, cleaned up the way they write.
This page says what happens, in plain words. The calls are in
`host-api-senses.md`, the traits an engine implements in `senses.md`, and
the events in `schema-revisions.md` (revision 15).

```
key ─> start ─> microphone ready ─> listening ─> stop ─> tail
    ─> the rules' text ─> (a model's clean-up) ─> typed, kept or copied
```

Everything that decides the text is a pure function in
`harness_senses::dictation`: no I/O, the same result on every machine.

## Keys

`dictation::keys` is a state machine driven by key edges with the key
events' own times.

- Hold to talk: letting go stops; a press shorter than the hold time is
  thrown away. Hold or tap: a short press locks the dictation hands-free.
  Toggle: one press starts, the next stops. A double tap can lock too.
- A chord needs a modifier unless it is a key no one types with (caps
  lock, escape, a function key, a side mouse button). Chords the system
  keeps for itself, chords of more than three keys and two bindings that
  clash are refused with a `key.*` code.
- Under secure keyboard entry a key that cannot be heard says so
  (`key_blocked`) instead of starting. A press while a dictation is still
  being typed is remembered, one at most, and starts the next one.
- Escape cancels; within 5 s of the start at once, later only when
  pressed twice.

## Starting

- A dictation needs the app's grant to hear the microphone and to type
  at the cursor (`typing: cursor`), and a press of the person's: a token
  minted from the key, good for 10 s. Nothing starts from a model.
- It does not start while a password field has the keyboard.
- The phase is `starting` until the microphone gives its first sound,
  then `listening`. `capture.end.ready_ms` says how long that took. With
  no sound within 2 s the dictation fails (`senses.unavailable`).
- After the stop the microphone stays open a little (0.2 to 0.6 s,
  longer while the person is still speaking) so the last word is not
  cut.

## How long

A dictation lasts 5 minutes unless the preset says otherwise
(`[capture] max_ms`, at most 20 minutes); a spoken message 2 minutes. In
the last 30 s a countdown shows. At the limit the dictation stops and is
typed as usual (`cap_reached`). 30 s of silence stop it too.

Nothing heard is typed: a capture with no speech ends `empty`
(`no_speech`, or `mic_silent` when the microphone gave nothing) and no
delivery is written.

## The rules

The finish reads the capture's `transcript` events from the log, in
order, and the rules shape them:

1. **Join.** Segments joined by one space; none between characters of
   scripts written without spaces.
2. **The person's words.** A near miss of a term the person added is
   written their way. An everyday word or a number is never replaced.
3. **Spoken commands** (`[capture] spoken`): `layout` (default) turns
   "new line" and "new paragraph" into breaks; `all` also turns
   "comma", "period", "question mark" and the like into marks; `off`
   leaves the words. "Period of" stays speech.
4. **Taking back.** "Scratch that" at the end of a sentence removes the
   sentence before it. No other words are a cue by rule.
5. **Replacements.** A trigger the person set ("my address") becomes its
   output, literally. While the text is cleaned up the output stands as
   a token `{{1}}`, so the clean-up never sees or changes it.
6. **Clean-up.** Fillers ("um", "uh") go; a word said three times in a
   row is kept once; each sentence starts with a capital; a final mark is
   added. No step changes a number, a term or a token.

The language the rules may rely on is recorded as `evidence` on
`capture.end`: chosen by the person, detected by the model, or unknown.
Rules that need a language do not run when it is unknown.

### Styles

The app in front decides the style, unless the person chose one for it:

| Style | For | Differs |
| --- | --- | --- |
| `sentences` | most apps | every rule |
| `chat` | messages | no full stop added to a single sentence |
| `mail` | mail | a line break after a greeting ("Hi Ana,") |
| `literal` | code editors, terminals | only the filler rule; never a line break or a control character |

A tone (`casual`, `very_casual`) drops a final full stop in chat and
mail, and in English lower-cases sentence starts. The built-in list
names only the system's own mail and messages apps: this repository
names no other product.

## A model's clean-up

`[capture] polish`: `rules` (only the rules), `model`, or `auto` (a
model when it would answer within 1,500 ms by the engine's measured
rates). A literal style, a refused target or an empty text always take
the rules.

The clean-up is a turn of its own that sees the dictation only: its
request holds the preset's prompt and one message, the app and field
names and the masked text between `<dictation>` lines. No screen text,
no cursor context, no earlier dictation, no term list and no
replacement output. It has no tools and no reasoning, and spoken words
never run a tool. Later requests leave it out.

Its reply is accepted only when it is a rewrite of the same words: not
blank, no delimiter line, between half and one and a half times as long,
every number, term and token kept, enough of the words shared. Else, or
past its deadline (4 s for `auto`, 60 s for `model`), the rules' text is
typed (`rules_fallback`, with `polish_fail`) and the person sees
`polish_fallback`.

## Where the text goes

The focus is read at the start and at the stop; `[capture] target` says
which counts (`stop` by default).

- Nothing is typed into a secure field, into a protected app, where no
  field takes text, or once the person moved to another app or field
  (`typing.moved`). The typing grant is checked again just before. No app
  is brought to the front.
- The text is fitted to the place, from one character on either side of
  the cursor: a space before it after a word, a lower-case first word
  inside a sentence, no full stop before more text. Those characters are
  never logged.
- The engine types by writing the field's selected text, by a paste, or
  by key strokes, in that order, and remembers what worked for the app.
  A paste puts the person's clipboard back unless they changed it.
- A line break is Shift+Return, never a key that sends or runs.
- `[capture] deliver = "copy"` puts the text on the clipboard instead.

`capture.delivered` says what became of it, with the text:

| Outcome | Meaning |
| --- | --- |
| `inserted` | Typed, and the app confirmed it |
| `unconfirmed` | Sent; the app did not say. It may be there |
| `kept` | Not typed: no field, or no sink. The text waits in the history |
| `refused` | Not typed there, with the reason's code |
| `failed` | Every method failed |
| `copied` | On the clipboard |
| `cancelled` | The person cancelled while it was finished; no text |

Nothing is typed later without the person's own act. A dictation left
unfinished by an engine stop is written `kept` with the rules' text the
next time the session is read.

## History

- `list_dictations` lists the caller's dictations, newest first, a page
  at a time, with the text typed and what became of it.
- Paste last (`redeliver_capture`) types a dictation again at the
  current focus, with the same rules for the new place, for
  `[capture] redeliver_ms` after it was first delivered (10 minutes by
  default). It needs a press of the person's of its own.
- `redact_capture` removes a dictation's text from the log: its
  transcript, its deliveries and its clean-up turn. Times, app and
  outcome stay, and the row says it was removed.

## A spoken message

A capture of kind `voice_input` is a message spoken into a composer: its
text is never typed by the harness. `capture_text` gives the composer
the rules' text, fitted to the draft around its span, and the person
sends it.

## What is never kept

No sound. No clipboard content. No cursor context. No vocabulary list
and no replacement table (only the output, in the text typed). The
activity list says the outcome, the method and the number of
characters, never the text, the app or the field.

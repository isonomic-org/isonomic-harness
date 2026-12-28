# Session event schema: revisions 2 to 9

The revisions after 1 of schema v1 (`docs/schema.md`), each additive. A
file's header says a revision only when one of its events holds an item
of it (`harness_core::Revised`).

## Revision 2

A file's header says 2 only when one of its events holds an item below
(`harness_core::Revised`); every other file keeps revision 1.

- `carry?` on `compacted.summary`: the summarised turns whose typed user
  text is shown word for word after the summary, in log order.
- `retry_after_ms?` on the error object of `attempt` and `turn.end`: the
  wait the model server asked for, in ms. Set by a model client only.
- An event of a type this build does not know counts as this build's
  revision.

Error codes the runtime starts to write (codes are open strings and do
not raise a file's revision): `context.overflow`, `model.empty`,
`model.output_limit`, `model.unreachable`, `model.overloaded`,
`model.rate_limited`, `model.bad_request`, `model.unknown`,
`loop.repeated_calls` and `loop.repeated_text` on `attempt` and
`turn.end`; `tool.cut_off` and `tool.not_now` on `tool.result`.

Rules that add no item:

- A `system` event with origin `notice`, a turn id and the wrap-up text is
  part of model history.
- A summary step may be followed in its turn by no `compacted` event: its
  summary was not kept.
- A reply step may end `failed` and be followed by a `compacted` event and
  another reply step in the same turn.
- A `user` event appears only right after `turn.start`.

## Revision 3

Captures: the events `capture.start`, `transcript`, `capture.end` and
`capture.delivered`, and the scope kinds `audio` and `typing`. The rules
are in `docs/captures.md`.

## Revision 4

Permissions: scope kinds `screen`, `app`, `store`; privacy tags
`contains_screen`, `contains_transcript`; `outside_frame` and `policy` on
`session.start`. The rules are in `docs/permissions.md`.

## Revision 5

Processes: `process.ended` (`process`, `code`, `reason`), `process.stopped`
(`process`, `by`) and `process.typed` (`process`, `chars`; never the
text). None holds output. The first two give the model one line in the
next request. Shell result meta adds `terminal`, `waiting`, `ended`,
`kept`, `lost` and `limits`. The rules are in `docs/kits-shell.md`.

## Revision 6

The approval rule `sensitive`: a file that usually holds secrets. New
`files.*` codes and meta fields raise no revision (`docs/kits-files.md`).

## Revision 7

Replies saved while they stream, and a question left for a new message.

- The event `assistant.partial` (`content`): every `PARTIAL_SAVE_MS`
  (3,000 ms, by the session's clock) while a reply step streams, the
  blocks the live channel showed since its last save: text as it may
  show while it streams, so never a call written as text, a reply that
  may yet be one call object, or white space still held at its end, and
  reasoning as streamed. The first block continues the last one saved
  when both are text or both reasoning (`harness_core::extend_reply`). A
  reply that ends within 3 s writes none. Each new attempt of the step
  (a retry, an empty reply asked again) saves from its own start. The step's `assistant` or `attempt` replaces every save before it;
  a save is never model history.
- The stop value `interrupted` on `assistant`: a restart found a reply
  step open, and seals it from the saves since its last `attempt`, with a
  stream chunk per save, before the `attempt` (`cancelled`) that records
  the cut request. The turn ends `interrupted` as before. The reply is
  history, cut off, not stopped by the person, and continue may extend it.
  A step with no save is sealed as before, with no `assistant`.
- `reason?` on `answer` (`moved_on`): the person sent a new message while
  an `ask_user` question was open, so the host closed it, `skipped`, and
  the call's result says so (`docs/ask.md`). A skip without a reason is
  revision 1 as before: the person chose Skip, or the host closed the
  question on a stop or a restart.

## Revision 8

The browser kit (`docs/kits-browser.md`):

- The event `browser.person_control` (`page`, `on`, `site?`,
  `signed_in?`; schema file `browser.v1.json`): the person took over a
  page of the session's browser (`on: true`) or handed it back
  (`on: false`, with the page's site and whether they signed in there).
  It is never model history and never enters a request. A file holding
  one says 8.
- The live delta kind `activity`: one line saying what a page tool call
  is doing (`Clicking button "Pay" on shop.example`), sent before the
  call and again with `: done` or `: failed` after it. Never logged.

Error codes (open strings, no revision): `web.site_blocked`,
`web.rate_limited`, `web.redirected`, `web.secret_in_address`,
`browser.site_blocked`, `browser.dialog_open`, `browser.person_control`.
Result meta fields of the web and browser tools are listed in
`kits-web.md` and `kits-browser.md`; they raise no revision.

## Revision 9

Memory, instruction files and skills the person starts (`docs/memory.md`):

- `memory_off?` on `session.start`: the session was created with memory
  off (`CreateOptions.memory = Some(false)`); a restart keeps it.
- `memory_layout?` on `system` (origin `context`): `{entries, more?,
  notes?, bytes}`, how the record's `memory` references are laid out as
  the block: the person's entries, then the agent's notes, then the line
  that names how many entries were left out.
- `instructions?` on `system.context`: the instruction files the record
  placed, changed or removed, each `{folder, dir?, name, bytes, shown,
  hash, trusted?}`.
- The block `skill` in `user.content` (`name`, `root`, `hash`, `part`,
  `parts`, `text`): a skill the person attached to the message. The
  model reads its `text`; it is not the person's words.

A file holding any of them says 9. The `tool.result.meta` keys `memory`,
`sessions` and `untrusted` of the memory tools need no revision: `meta`
is free-form.

## Revision 10

Agents (`docs/agents.md`), in the part `agents.v1.json` and the session
and tool parts:

- `session.rewind`: `{rewind, what, before, at_seq, undone, kept?,
  undoes?}`, a rewind of the session's files, its conversation or both.
  The fork reason `rewind` marks the session a rewind forked.
- `flags?` and `depth` on `session.start`: a helper's two flags when its
  task was handed over, and its depth (0 for a session of the person).
- `mode?` on `session.status`: `normal` or `plan`, from the next step.
- `untrusted` on `system`: a notice that quotes untrusted content.
- The scope kind `session` (`delegate_task`, scope id `self`).

A file holding any of them says 10.

## Revision 11

Other kits (`docs/kits-documents.md`), in the part `feedback.v1.json`
and the attachment definition:

- `width?` and `height?` on an attachment: a picture's size in pixels.
- `feedback`: `{message?, rating?, note?, category?}`, the person's
  judgment of one assistant reply (`positive` or `negative`; absent
  clears an earlier rating), or a remark on the session without
  `message`. The latest per message counts; the event
  never reaches a model request.
- The tools `image_read`, `present_files`, `artifact_write` and
  `doc_convert` (`since_revision` 11).

A file holding any of them says 11.

## Revision 12

The computer kit (`docs/kits-computer.md`):

- `vision?` on `step.start`: true on a reply step whose model reads
  images; its request carries the newest two pictures by reference.
  Absent when false, so no earlier file changes.
- The tools `screen_read`, `screen_act`, `screen_apps`, `screen_wait`,
  `screen_look`, `screen_steps`, `screen_point`, `clipboard_write` and
  `clipboard_read`.

A file holding a `vision` step says 12.

## Revision 13

The screen in a turn (`docs/screen.md`):

- `screen?` on the context record: the note of a glance (`app`,
  `bundle`, `window`, `source`, `bytes`, `hash`, `unchanged`,
  `excluded`, `redacted`, `at`) with its `text` empty; the part itself is
  in the record's `text`. `screen_skipped?` names why a wanted glance
  was not taken; `screen_failed?` is the code of one that failed.
- `glances?` and `paused_ms?` on `capture.end`, for a `screen_watch`.

A file holding any of them says 13.

## Revision 14

Audio and speech (`docs/captures.md`, `docs/kits-speech.md`):

- `capture.gap`: a stretch of a capture with no text (`lost`, `paused`,
  `slept`, `silent`, `rebuilt`), merged and written in time order.
- On `capture.start`: `slow`, `system_scope`, `system_path`,
  `scope_fallback`, `mic_mode`, `device` (a name, never an identifier),
  `device_fallback`, `channel`, `vocabulary_cut`.
- On `transcript`: `forced` (cut at the longest a segment may be) and
  `speaker` (reserved).
- On `capture.end`: `gap_ms`, `corrected`, `mic_modes`,
  `mic_modes_more`, `languages`, and `looped`, `echo`, `short` in
  `dropped`.
- On `turn.start`: the cause `capture`, `capture` (the capture the turn
  finishes) and `fresh` (its requests hold the system prompt and this
  turn only).
- The tools `audio_transcribe` and `speak`.

A file holding any of them says 14. No earlier file changes.

## Revision 15

Dictation into any app (`docs/dictation.md`):

- `capture.delivered` now says what became of a dictation's text: the
  app, `field`, `method`, `chars`, the outcomes `inserted`,
  `unconfirmed`, `kept`, `copied`, `cancelled` (with the earlier ones),
  `polish` and `polish_fail`, `style`, `tone`, `language`, `clipboard`,
  `redelivery` (paste last) and `lost_ms`.
- `capture.redacted {capture}`: the person removed this dictation's
  text. Its `transcript` events then hold an empty `text`, and its
  `capture.delivered` an empty `text`; its clean-up turn's messages are
  emptied.
- On `capture.end`: `ready_ms` (the start to the microphone's first
  sound), `empty` (`mic_silent`, `no_speech`) and `evidence` (the
  language the text rules relied on, and how it is known).
- A clean-up turn is a capture turn with `fresh`: its requests hold the
  system prompt and that turn only, and later requests leave it out.

Neither new event carries a turn or a step, and no request holds them.
A file holding any of them says 15. No earlier file changes.

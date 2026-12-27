# The runtime

What the loop does between a person's message and the end of the turn:
how it builds requests, keeps them inside the model's window, waits,
recovers and stops. The numbers and texts are in
`harness_core::runtime`; the events are in `schema.md`, the host's calls
in `host-api-as-built.md`.

## Requests

- **One history, two ways to build it.** `history::request_for(events,
  step)` rebuilds a step's request from the log alone.
  `view::HistoryView` takes the events one by one and builds the same
  request without reading the log again, so a step costs the same on a
  long thread. Debug builds compare the two on every step and end the
  turn with `loop.history` when they differ; tests compare them on every
  fixture. An idle session drops its view and builds it on its next input.
- **The prefix stays.** A request begins with the parts of the one before
  it: system text, tools and messages change only when they must. The
  tools and the system text of a turn are fixed at its start; the skill
  catalog does not move with use. `Report::Step` says for each reply and
  summary step whether the prefix changed and why (`PrefixReason`);
  `cargo xtask report` counts them per fixture. `Unknown` is a defect.
- **Hints.** `ModelRequest.hints` carries a cache key and the number of
  leading parts shared with the previous request. Neither is part of the
  request's bytes or digest.

## Tokens and compaction

- **Estimate.** Characters count by class in twelfths of a token, with
  overheads per message and tool and a 10 percent margin; a measured
  `tokens_per_kchar` replaces the rate for plain letters. Once the model
  server reports the input tokens of a reply, the estimate is anchored on
  that number and counts only what was added since.
- **Budget.** The smaller of the preset's `budget_tokens` and 85 percent
  of the model's window less the output limit. Past it a compaction runs
  before the step and goes on to a low-water mark at 70 percent of the
  budget, so the next steps do not compact again.
- **Order.** Long tool results are trimmed first, oldest first; then
  older turns are summarised; without summaries a fixed note stands for
  them. A summary step sends the conversation as the reply would, with
  `SUMMARY_PROMPT` as one more user message, so the server's cache holds.
  What the person typed recently is carried word for word after it.
- **Guard.** A summary that is cut, empty, holds a call or does not make
  the request smaller is not kept. Two strikes in a row turn summary
  steps off until a compaction that helps.
- **On request.** `Input::Compact` marks an idle session; its next turn
  compacts to the low-water mark before the first step. The mark is not
  logged and is lost when the session is unloaded; a continue leaves it
  for the next turn. It is refused as
  `NothingToCompact` when no plan exists and also when the plan would
  not make the request smaller.
- **Context reports.** `Report::Context` before each reply step, after
  each reply (with the tokens the server counted) and after each
  compaction: used, window, budget, and the parts.

## When the model fails

- **Transient errors** are tried again at most twice in the same step,
  with the same bytes, after 500 ms and then 1 s, or after the wait the
  server named. The loop asks for `Output::Wake`; it never sleeps. A named
  wait over 10 s ends the retries. Waiting counts toward the turn's wall
  limit. A request that timed out (`model.timeout`, from the server or
  from the hang watch after `policy.hang_ms` of silence) is not tried
  again once its step has retried, so a model that says nothing ends the
  turn after two waits.
- **`context.overflow`** ends the step, shrinks the session's window to
  85 and then 70 percent, compacts and asks again in a new step. When nothing could be made
  smaller, the turn ends: what the server refused is not sent again.
- **A cut reply** (output limit): complete text stays; its calls are
  answered `tool.cut_off` and do not run. Two such replies in a row end
  the turn with `model.output_limit`.
- **An empty reply** is asked for once more (`model.empty` on the
  attempt). A second one is recorded as it is and the turn ends `done`
  with the reason "The model gave no answer."
- **Usage** of failed and cancelled attempts is metered. A reply with no
  usage is metered by its estimate.

## When the model repeats itself

- **Calls.** Equal calls with equal results are counted per turn, also as
  a cycle of two or three calls. Equal calls of one step count once,
  because the model had not read the first result when it made the
  second. The third repetition adds `REPEAT_NOTE` to the result; the fifth
  ends the turn with `loop.repeated_calls`.
- **Text.** A window of 50 characters that comes back ten times close
  together stops the reply (`loop.repeated_text`), cut to where the loop
  began. Code blocks, lists, tables, headings and drawn lines are not
  counted. A reply cut this way cannot be continued.

## Limits and the queue

- **Wrap-up** (`limits.wrap_up`, off by default): when the step limit
  ends a turn whose last reply asked for tools, `WRAP_UP_NOTICE` is
  written as a `system` event and the model gets one more reply of at
  most 256 tokens with no tools. A call in it is answered
  `tool.not_now`. The turn still ends with its step budget, and the notice
  stays in history.
- **Queue.** At most 16 messages wait while a turn runs; one more is
  refused as `Busy`.
- **Titles.** Asked for from the first 600 bytes of the message and 300
  of the reply, 24 tokens at most, cut to 80 characters. After 30 s the
  heuristic title is used, so a slow title never holds the queue.

## Loading a session that stopped in a turn

The log is sealed, and no tool runs: an open approval or question is
closed, each open call gets one result, and the step and the turn end
`interrupted`. The result says `NOT_STARTED` when the log shows that the
call still waited for the person or was denied, else `OUTCOME_UNKNOWN`:
it may have taken effect. The first request afterwards has the bytes the
log gives.

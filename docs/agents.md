# Agents: helpers, lists, questions and plan mode

Package 09. What is built is below; the host calls are in
`host-api-agents.md`; what is left is listed in `status.md` (28
December, agents).

## Helpers (`delegate_task`)

The kit `agents` has one tool, `delegate_task` (`task`, required, and
`title`): "Hand one self-contained reading task to a helper that cannot
change anything. You get its report. It sees only what you write in
task." Effects: reads private data, ingests untrusted content; parallel;
scope kind `session` with the one scope id `self`, which needs no grant.
It is offered when `agents` is in `[kits] use`, the session is
interactive, the depth limit is at least 1 and the profile has a helper
slot (`Offer.helpers`: 1 on `intel`, 2 elsewhere).

The tool (harness-toolkit `agents`) checks the task (trimmed, 1 to 8,000
characters; the title is cut to 60 and falls back to the task's first
line), then asks the host's `Helpers::run` for a helper and waits.
`FakeHelpers` is the scripted one.

A helper's tools are `child_tools(parent's offered specs)`: engine tools
not in `NEVER_CHILD` whose effects only read (`access::reads_only`:
reading private data and untrusted content, and acting outward on scope
`web`, a fetch). Its limits are `child_limits(parent, left, rule)`
(harness-policy): a share of the parent's turn limits (`[delegate]
share_percent`), never more than what is left, steps at most
`[delegate] steps`, wall time the preset's or the profile's
(`Offer.helper_wall_ms`). The depth is the parent's
(`session.start.depth`) plus one, at most `min(max_delegation_depth, 4)`.

In a session of class `delegated` nobody can be asked: the policy's
`for_class` turns every ask into a denial with code
`delegate.needs_person` and the text `This needs the person. Do not try
again; say so in your report.` No approval request or question is
written.

The report: a first line by how the helper ended (`The helper
finished.`, `The helper ran out of room.`, `The helper was stopped.`,
`The helper failed.`), the line `This is the helper's own account; check
anything that matters.`, then its last reply cut to the report cap
(`report_cap(result_cap, room, running)`), or `The helper produced no
report.`. Outcome ok only when it finished; otherwise `delegate.failed`
or `delegate.stopped`. Meta: `child`, `steps`, `usage`, `stop`,
`needed_person`. Refusals: `delegate.off`, `delegate.too_deep`,
`delegate.too_many`, `delegate.limit`.

The built-in preset `delegate` is the helper's (`docs/presets.md`), cut
by the parent's so a helper never does what its parent may not: the
parent's `[policy] deny` rules and `[web] deny` sites are added, `[web]
allow` is the parent's (or the sites both list), autonomy is the
stricter of the two and `allow_outward` keeps only the tools both list.

The host (`HostHelpers`) starts the helper as a session of class
`delegated` with the parent's app, principal, profile and model, the
parent's flags, `depth` and `parent` in its `session.start`, and the
task as its only message (cause `delegate`, never heard as the person).
It waits for the helper's turn to end; past its step or wall limit the
helper gets the notice `OUT_OF_ROOM` and one grace step with no tools.
At most `max_children` helpers run at once in a session tree and
`max_per_turn` start in one parent turn. A helper spends its parent's
turn: its tokens and cost count toward the parent's turn limits, so the
next helper's share is cut from what is truly left, a helper is refused
(`delegate.failed`) when nothing is left, and the parent's turn ends
with the budget stop once the sum reaches a limit.

## The to-do list and the plan

`todo` (`add`, `start`, `done`, `undo`, `remove`, `list`) keeps at most
50 items of at most 200 characters, one of them underway; `plan` records
at most 20 steps and the step underway. Both are read back from the log
(`harness_core::lists`), so a fork copies them and a restart keeps them.
A summary keeps the open items: the harness adds `Open items:` and the
open items (at most `Offer.open_items_chars`) after the summary text.
After 12 reply steps without a list call, a notice says `Your to-do list
has not changed for a while. Update it or go on.`

## Notices

A notice is a `system` event with origin `notice`, placed before the
next reply step (at most four a step) or at the next turn's start; the
model reads it as `[Notice] <text>`. `system.untrusted` marks one that
quotes untrusted content and sets the session's untrusted flag.

## Questions

`ask_user` limits and the skip rule are in `docs/ask.md`. The ask
widgets are offered with short schemas; the strict ones still check
every call.

## Plan mode

`Host::set_mode(caller, session, mode)` (the shell or the owning app)
writes a `session.status` with `mode` and tells the model by notice
(`Plan mode: look around and ask questions, change nothing, then call
plan with your steps.`, `Plan mode is off.`). While it is on, a call
that is not a read by `reads_only` over its narrowed effects is denied
with `plan.read_only` and no card. An ok `plan` call becomes the
review: `Review the plan`, choices `1` Approve and `2` Keep planning,
free text allowed. Approve writes mode `normal` after the result `Plan
approved. Plan mode is off; carry it out from your next step.`; keep
planning returns `The person wants changes: <text>`; closing it returns
`The person closed the review. Plan mode stays on.` In a session that
is not interactive, `plan` in plan mode returns `plan.no_reviewer`.

## Codes

`delegate.off`, `delegate.too_deep`, `delegate.too_many`,
`delegate.limit`, `delegate.failed`, `delegate.stopped`,
`delegate.needs_person`, `ask.dismissed`, `plan.read_only`,
`plan.no_reviewer` (`harness_core::kits::agents::errors`).

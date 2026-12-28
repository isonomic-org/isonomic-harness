# Status, 28 December: agents

Moved from `status.md`.

## 2026-12-28: agents (package 09), first part

Built: schema revision 10 (`session.rewind`, `session.start.flags` and
`depth`, `session.status.mode`, `system.untrusted`, fork reason
`rewind`, scope kind `session`); the to-do list and plan read back from
the log, with limits; notices before a step, the stale list notice and
the open items kept by a summary; `ask_user` limits and the skip rule;
the short offered ask schemas; the `delegate_task` spec, the `agents`
kit in harness-toolkit (`child_tools`, the report, `FakeHelpers`); the
class rule and the plan mode rule in harness-policy, `child_limits`;
`[delegate]` and the built-in preset `delegate`; plan mode in the loop
and `Host::set_mode`, with the review on `plan`.

Deviations:

- `Input::TextNotice` carries a text notice: `Input::Notice` already
  carries the engine's notices. A turn's notices follow its `user` and
  context events, not `turn.start`.
- `agents.v1.json` holds `session.rewind`, `mode` and `rewind_what`;
  the new fields are in `events-session.v1.json` and
  `events-tool.v1.json`. An extra fixture, `rewind`, covers the new
  event; `components` changes with `asks` (both offer ask widgets).
- `ask_review` (widget tier) is offered with its strict schema.
- The review question carries no plan text (a question has no detail
  field); a closed review returns its text and the turn goes on.
- The `delegate` preset keeps `[context] link = true` (date and
  language need it); `Input::Delegate` opens its turn with no request
  context. A mode change keeps the status as it stands.
- T-AGT-16-3 is a harness-toolkit test (`child_tools` lives there);
  T-AGT-17-1 counts `acts_outward` on scope `web` as a read, as
  `reads_only` does; T-AGT-08-2 uses stop `stopped` for its fifth case
  (`cancelled` gives the call's cancelled result).
- Extra public items: `lists::{todo_spec, plan_spec, STALE_LIST}`,
  `kits::agents::errors::ALL`, `notice::Notice::plain`,
  `HelperRequest::new`.
- Second part (same day): the host's helpers, `stop_child`, helper
  listing, `turn_changes`, the rewind calls, the attention feed,
  interrupted sessions and `RESTARTED`, the `agents` contract suite,
  the fixtures `delegate-basic` and `delegate-child`,
  `docs/host-api-agents.md`. Its deviations:
  - Tokens use `Target::Rewind { before, what }` and
    `Target::RewindUndo { rewind }` (the plan's `ActionKind`).
  - A delegated call denied by `for_class` has outcome `denied` (the
    tests say `error`), as every policy denial.
  - `recover()` counts the sessions it loaded, finished ones too
    (T-AGT-24-1 asserts 4).
  - `turn_changes` counts only `run_command` results with outcome ok;
    T-AGT-20-2 runs `changes_of` on events, T-AGT-06-3 is an in-crate
    test (meters have no public reader). `ChildScript` is not `Eq`.
  - An undo kept by `FileSystem::undo_keep` never holds back an earlier
    undo and is not listed as a change (needed to walk a turn back).
  - A rewind preview counts a change as undone when a newer change of
    the same path in the walk is.
  - Continuing an interrupted turn with no partial reply opens the turn
    without a prefill (the loop and `request_for` agree).
  - No `ChildDone` attention item and no `session.status` ask-wait item.
  - Completion notices (AGT-22) are the `process.ended` notices of
    package 05; `completion_notice`, its four-per-step cap and the lost
    notice are not built; T-AGT-22-1 to 22-4 are left out.
  - Extra public items: `AttentionFeed::ready`, `MemoryHost` keeps
    `action_token(caller, session, Target)`.
  - Left out (V2 features): T-AGT-25-1 to T-AGT-31-1.
- Review fixes (same day). Their deviations:
  - A helper's preset is the built-in `delegate` cut by its parent's:
    the parent's `[policy] deny` rules and `[web] deny` sites are added,
    `[web] allow` is the parent's (or the sites both list), autonomy is
    the stricter and `allow_outward` keeps only tools both list.
  - Helpers' tokens and cost count toward the parent's turn limits, not
    only its session meter: the next helper's share is cut from what the
    turn truly has left, a helper is refused (`delegate.failed`) when
    nothing is left, and the parent's turn ends with the budget stop
    after the step in which the sum reached the limit. Helper steps do
    not count toward the parent's step limit.
  - `stop_child` for another app's session is `NotFound`, as every
    other call (T-AGT-09-3 and rule 6.2 say `Unauthorized`).
  - Archiving a session archives its helper sessions too, and
    unarchiving unarchives them.
  - A real rewind whose file walk fails part way still records the
    rewind (what was undone so far) before it answers the error.
  - The delegation check runs before the helper's session is stored;
    no public call reaches its refusal today, so no test does either.
  - Extra public item: `ToolResult::meta_str`.

API changes other repositories must follow: the ask widgets are offered
with short schemas and new descriptions (`AskSpec.offer`); `ask_user`
takes at most 500 characters and 2 to 5 options of 1 to 80, ids `1` to
`n`; `harness_loop::Input` gains `TextNotice`, `Delegate` and `Mode`;
`Preset` gains `delegate`; a built-in preset `delegate` exists.

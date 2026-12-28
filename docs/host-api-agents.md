# Host API: helpers, rewind, changes, attention

Package 09 (schema revision 10). The calls below are on `Host`; the
types are in `harness_host`. What a helper is and does is in
`agents.md`.

## Helpers

| Call | Shape | What it does |
| --- | --- | --- |
| `stop_child` | `(caller, &SessionId, &CallId) -> ()` | Stop the helper started by this `delegate_task` call. The shell or the owning app, past `may_answer`; another app's session, or a call with no running helper, is `NotFound`. The parent's call ends with `delegate.stopped` and what the helper said so far; the parent's turn goes on. |
| `list_sessions` | `SessionFilter.class` | Helpers are listed only when `class` is `Some(Delegated)`. `SessionSummary.parent` names the parent session and call. |

A helper session takes no input: `send`, `continue_reply`,
`fork_session`, `rename_session` and `set_mode` on it are
`Unauthorized`. `cancel` on a parent first cancels its helpers' turns,
deepest first; archiving does the same and archives the helper
sessions with it (unarchiving unarchives them). A helper runs on its
parent's model; its usage goes on its parent's meter, its parent's turn
and its app's. While it
runs, the parent's subscribers get `Update::ChildProgress` (child, call,
title, steps, tokens, elapsed), which is never stored.

`MemoryHost::helpers()` gives the host's `Helpers`, which the `agents`
contract suite (`harness_toolkit::agents::contract::run`) checks.

## Changed files of a turn

`turn_changes(caller, &SessionId, &TurnId) -> TurnChanges`: one
`TurnChange` per path (kind `Created`, `Edited`, `Moved`, `Deleted`;
`added` and `removed` summed from the calls' meta; the last call), by
path, at most 200 with `more` counting the rest, and `commands`, the
`run_command` calls that ran. Another app's session is `Unauthorized`.
`changes_of(&[SessionEvent])` is the same from a turn's events.

## Rewind

| Call | Shape | What it does |
| --- | --- | --- |
| `rewind_preview` | `(caller, &SessionId, &TurnId, RewindWhat) -> RewindReport` | What a rewind would do; changes nothing, `rewind` is `None`. |
| `rewind_session` | `(caller, &SessionId, &TurnId, RewindWhat, &UserActionToken) -> RewindReport` | Back to before the turn. |
| `rewind_undo` | `(caller, &SessionId, &str, &UserActionToken) -> RewindReport` | Put back a rewind's file changes, once, within 24 hours. |

The caller is the shell or the owning app, past `may_answer`. With a
turn open: `NotAtTurnBoundary`; an unknown turn: `NotFound`. The token
is minted for `Target::Rewind { before, what }` (or
`Target::RewindUndo { rewind }`), lives 120 s and is spent by one call;
any other gives `MissingUserAction` before anything changes.

`both` and `conversation` fork before the turn with reason `rewind`;
`files` keeps the session, which gets the notice
`FILES_REWOUND` at its next turn. `both` and `files` put back the
changes the turns since made (results with meta `pre_image`), newest
first; a file changed since is kept (`changed since`), one gone is kept
(`no longer there`); with `conversation` every change is kept as `not
requested`. Background processes the turns started are stopped.
`not_reversible` counts calls that changed something and kept nothing.
The session that goes on gets a `session.rewind` event (ids `rwd_0001`,
`rwd_0002`, …) and an audit record of kind `session.rewind`.

## Attention

`subscribe_attention(caller) -> AttentionFeed`: an app gets its own
sessions, the shell all. The feed first yields the kept items (the
latest per session that is not `Cleared`), oldest first, then live
ones; `next()` waits, `ready()` takes what is there. An `AttentionItem`
holds the session, its title, the kind and the time only. Kinds by
event (`attention_of`): turn end `done` gives `Done`; `failed`,
`rejected`, `refused` give `Failed`; `budget` gives `Limit`; an approval
request `NeedsApproval`; a question `NeedsAnswer`; a decision, an
answer, a turn start or a cancelled or interrupted end give `Cleared`
when something is kept. Helpers give none. A purged session's kept item
is cleared.

## Interrupted sessions

`SessionFilter.interrupted = true` lists interactive sessions whose last
turn ended `interrupted`, the latest first, at most 10 a page;
`SessionSummary.repeated` is set when the last two turns both ended so
and the later was a continue. `continue_reply` on such a session opens a
turn with cause `continue`, with the notice `RESTARTED` before its first
step; with no partial reply it goes on from the history without a
prefill.

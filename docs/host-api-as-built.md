# harness-host API: as built

`host-api.md` is the contract. This file lists where the build differs
from its first publication; every such change is also in `status.md`.

- **Calls take a resolved `Caller`.** The engine resolves the capability
  token with `ScopeResolver::resolve` and passes the `Caller`. `Caller` has
  `shell()` and `app(name, kind)` constructors.
- **`decide_approval(caller, session, id, decision, token: Option<UserActionToken>)`.**
  `None` answers `MissingUserAction`, the same as an unverified token.
- **User-action tokens are single use.** As in the SDK's change in
  isonomic-sdk#128: a token is for one pending approval of one session and
  one decider (the app, or the shell), good only for that decision and
  spent by it. Every token for an approval is void once the approval is no
  longer pending: decided, timed out, its turn cancelled, its session
  purged. `MemoryHost::user_action` mints only for an approval pending in
  that session that the caller may decide (`may_answer`), and otherwise
  returns a token that decides nothing; tokens are opaque (`ua-<n>-<hash>`),
  so one built from the ids decides nothing. `decide_approval` checks the
  caller and that the approval is pending before it checks the token, so a
  refused call spends none. `ScopeResolver::verify_user_action` states the
  contract an engine's resolver meets; `harness_host::user_actions::contract`
  is the suite it runs (`MemoryScopes` passes it).
- **Who answers a question.** `answer_question` takes the callers that
  may decide an approval: the shell, or the owning app unless it is a View
  or third-party code (`NotAllowedToDecide`, nothing written;
  `harness_policy::may_answer`).
- **`answer_question(caller, session, id, answer, token: Option<UserActionToken>)`.**
  An answer needs a verified user-action token too, by the approvals'
  rules: minted only for an open question the caller may answer
  (`MemoryHost::answer_action`, `MemoryScopes::mint_answer`), spent by one
  answer, void once the question is answered or closed (cancelled turn,
  purge). `None` or a token that does not verify answers
  `MissingUserAction`, checked after the caller and the size, so a refused
  call spends none. The check is the required
  `ScopeResolver::verify_answer_action(caller, token, session, question)`;
  `user_actions::contract` runs every check for questions as well, and a
  token for an approval never answers a question.
- **Answers with values and component actions need a token.**
  `client_tool_result` takes a fifth argument, `token`: an ask call's ok
  result that carries values needs one minted for that open call
  (`MemoryHost::result_action`), else `MissingUserAction` and the call
  stays open; a result of only `{"answered": false, ...}` blocks with no
  `values`, errors and other tools' results need none. `Input.user_action` carries the token for a message that
  holds a component action (`MemoryHost::component_action`). The
  provided `ScopeResolver::verify_action(caller, token, session, target)`
  checks any `user_actions::Target` (approval, question, `Result`,
  `Action`); by default it refuses the two new kinds. `docs/components.md`.
- **Live output.** `Host::tool_output(caller, session, call, text)`
  publishes a running call's output as a `tool_output` delta; never
  stored.
- **Pending work is named by (session, id).** `decide_approval`,
  `answer_question` and `client_tool_result` take the session before the
  id, and `ScopeResolver::verify_user_action` takes the session before the
  approval. In harness-policy, `Approvals::get` and `Approvals::take` take
  `(session, id)`.
- **A picked model.** `CreateOptions.model: Option<String>` replaces the
  preset's reply model for that session (`None` or blank: the preset's).
  The name is trimmed; one over 200 bytes or with a control character is
  refused with `HostError::Model` (code `model.name`). It is recorded as
  `session.start`'s `model`, so resume and forks run on it. The log is the
  source: `SessionSummary.model` and `SessionMeta.model` follow it when a
  session loads.
- **Compaction follows the model's window.** For every session, picked
  model or not, the budget is the smaller of the preset's and
  `ModelCaps::context_tokens` less the output limit; 0 means unknown. The host does not
  check that the caller may use the model; the engine does, first.
- **Session ids** are never minted twice, across restarts and purges.
- **`purge(caller, app)`** is shell only: it clears the app's meter and
  audit records. If a store fails it answers the error and the host holds
  none of the app's sessions; what the stores kept loads again and the
  next purge finds it (rows go last). The same holds when the call's
  future is dropped before it ends. A second purge of the app meanwhile
  waits for the first to end, then purges what is left and answers for
  itself.
- **A purge and running tools.** An engine tool, or a kit call's
  resolve, that is running when its session is purged is dropped where
  it waits, and the purge deletes nothing until it has been: a tool
  written for the host must be safe to drop at any await. A tool that
  blocks its thread holds the purge until it returns. A purged session
  is never treated as failed: no `session.fault` record, no rebuilt
  loop. A fork made as a purge of its app ends answers `NotFound`.
- **`Subscription::next_update()`** and the `Update` enum: one call that
  awaits a durable event or a live delta.
- **`get_artifact(caller, artifact, version: Option<u32>)`.** The latest
  version when `None`.
- **`activity(caller, app: Option<AppId>)`.** Filters by app; shell only.
- **`Subscription::next()`** returns the next durable event, or `None` after
  a purge. `Subscription::deltas()` drains the lossy live deltas. A delta
  wakes the waiter but `next()` stays pending; the future can be dropped
  between polls without losing an event, so a waiter polls it, drops it
  when pending, and drains `deltas()`.
- **`SessionStore::list_meta(owner, after, limit)`** answers one page of
  rows in ascending order of session id, after the id `after`; an empty
  page ends the list. The host applies `SessionFilter` and reads every
  page (`harness_log::all_meta`) where it needs all rows: a list, a
  purge, recovery, the first new id. **`SessionStore::get_meta(session)`**
  answers one row, or `None`: a session and a fork's parent load from it.
- **New trait `PresetStore`** (`Deps.presets`, required), with
  `MemoryPresets`: `put(record)` keeps one version of an app's preset
  (owner, id, version, TOML text), `list()` answers every record and
  `remove(owner)` deletes every record of one app.
  `put_preset` writes the store first, valid or not, so version numbers
  go on after a restart; a version the store did not take is not kept
  (`HostError::Store`). The host reads the records once, before its
  first call that needs a preset, and checks each text again against the
  ceiling it has now. Built-ins are never stored.
- **`remove_app(caller, app)`** (shell only) is `purge` and then, inside
  the purge, the deletion of every preset the app stored, every version
  with its text, from the store and the host: for an app that is
  removed. `purge` keeps the presets, so an app that goes on creates
  sessions as before. While it runs the app stores no preset
  (`InvalidPreset`); while a version of one of its presets is being
  stored, or another removal runs, it deletes nothing and answers
  `InvalidInput`. When the preset store fails, its error is the answer:
  the sessions are gone, the host keeps the presets and the next call
  removes them. A call dropped while the store deletes them leaves the
  host holding none of them, though the store may still hold some.
  After either, the app stores no preset (`InvalidPreset`) until a
  removal ends. A session being created when its app is removed is not
  kept (`NotFound`) if it read its preset before the presets went; a
  plain purge keeps the presets and lets such a create go on.
- **An app's preset never has a built-in's id**: `put_preset` refuses
  it with an `id` diagnostic and does not store it.
- **A stored session runs on its own preset.** It loads on the version
  it was created from. A built-in whose version has moved on runs on the
  built-in of the same name as it is now. When the preset is not kept
  the load answers `HostError::PresetMissing(PresetRef)` (new), and
  `InvalidPreset` when it no longer passes; it never runs on another
  preset. `recover()` records either as `session.recover_failed`.
- **A question survives a restart.** Loading a session whose open turn
  waits only on an `ask_user` question (the step's other calls all have
  their results, no approval is open) keeps the turn open:
  `open_session` lists the question and `answer_question` goes on with
  the turn. Any other open turn is sealed as `interrupted`, as before.
- **A reply cut by a crash keeps its saves.** Subscribers see an
  `assistant.partial` every 3 s while a reply streams; on load, an open
  reply step with saves is sealed as an `assistant` with stop
  `interrupted` from them (`docs/schema-revisions.md`, revision 7).
- **A message closes an open question.** `send` while an `ask_user`
  question waits (also after a restart) closes it with an `answer`
  `skipped`, `reason: moved_on`, by the host; `open_session` no longer
  lists it, and the message has its own turn after the asking one.
- **`CreateOptions.limits`** are recorded as `session.start`'s `limits`,
  so they hold after a restart and for forks. Limits that set nothing
  record nothing.
- **`CreateOptions.components`**: the show and ask components the app
  can draw, and optionally its catalog text (`docs/components.md`).
  Checked at creation (`HostError::InvalidInput` with the reason; a
  catalog from an app that is not first-party is refused), recorded as
  `session.start`'s `components`, and kept after a restart and for
  forks. Of the preset's display and ask tools only those in the set are
  offered; the catalog joins the system text while one is.
- **New trait `Locale`** (in `Deps`): the request context for a session
  (date, time zone, language, and a location only when the person opted in).
  The engine owns these values, and the context link records them.
- **`Host::new(Deps, HostConfig)`.** `HostConfig` holds the preset ceiling,
  per-session and per-app limits, the engine tools, the subscriber queue
  size, the watchdog period and the hardware profile.
- **New error `HostError::InvalidTools(reason)`** for a refused client tool
  registration.
- **New error `HostError::InvalidInput(reason)`** for input the host does
  not take: a `send` with no text, attachment or mention (it opens no
  turn), and a title over 200 bytes or with a control character, in
  `rename_session` or `CreateOptions.title`.
- **`Host::tick()`** runs the watchdog and deadlines. A background task also
  calls it every `watchdog_ms`.
- **MemoryHost** also has `insert_token(token, caller)` (and
  `MemoryScopes::insert`) for tokens issued elsewhere, such as the SDK
  testkit's `apps.grant`. It has `caller(token)`, `run()` and
  `block_on(fut)`, and it exposes its parts as public fields (`store`,
  `model`, `clients`, `scopes`, `blobs`, `spawner`, `clock`). The scripted
  model is `ScriptedModel`, with `text`, `calls`, `push` and `hang` (a
  reply whose stream then never yields again), and `Reply::Paced` (each
  event once the clock reads its time). `next_wake()` is the earliest
  time a session waits to be woken at.
- **A hang** is a turn that makes no progress for the preset's `hang_ms`
  while it is not waiting on a person or a client app. With a model
  request open, the request is cancelled and fails with a transient
  `model.timeout`, tried again once at most, and the session stays open. With engine tool calls
  running, each is stopped and answered with a `tool.timeout` error,
  and the session stays open; otherwise the session fails. A request's
  token is dropped once its stream has nothing more to deliver, so
  "open" means still streaming. A cancelled engine tool call's task
  stops where it waits, even on a tool that never returns; a shell kit
  call is asked to stop and ends by itself. A **panic** inside a loop
  rebuilds that session from its log with the turn sealed as failed.
- **`Deps.kits`**: the kits (`harness_tools::Kit`): `FilesKit`,
  `ShellKit` (which takes the grants), `WebKit` and `BrowserKit` from
  harness-toolkit, `SkillsKit` from harness-skills, or the engine's own.
  Their tools are offered after the configuration's, in the kits'
  order, through the same filters. Each kit is told when a session
  opens or forks (`open`), when a call is cancelled (`stop`; the shell
  kit's calls end by themselves, `stops_calls`), when sessions are
  archived or the engine stops (`end`), when they are purged (`end`,
  then `forget` before blobs and logs go, then `drop_sessions`), and
  when a person's message is logged (`heard`). The fields `files`,
  `skills`, `web` and `exec` are deprecated: each becomes its kit,
  ahead of `kits`. `MemoryHost::builder()` takes `.kit(k)`,
  `.model(m)`, `.profile(p)`, `.clock(c)`, `.config(cfg)`, `.memory(m)`
  and `.restarted(store, presets)` (a host started again over another's
  stores); the `with_*` constructors are made with it.
- **Memory** (#15 to #20, `docs/memory.md`): `harness_host::MemoryStore`,
  `MemoryResolver` and `Resolved` are harness-memory's. The SDK's memory
  interface calls `memory_list`, `memory_get`, `memory_put`,
  `memory_pin`, `memory_forget` and `memory_reset` (with `MemoryQuery`
  and `MemoryPut`);
  `ScopeResolver::memory_grant` (default `None`, memory off) and
  `MemoryScopes::set_memory` give an app its `MemoryGrant`.
  `MemoryHost.memory` is a `FakeMemoryStore` under `MemoryKit`, which
  the host turns into the three memory tools; a purge keeps memory.
- **`HostError` is `#[non_exhaustive]`**: a caller outside the host
  matches it with a wildcard arm, and treats a kind it does not know as
  a generic error. Two kinds are new: `Busy` (a turn is running and the
  call needs an idle session; also `send`'s answer to a 17th waiting
  message) and `NothingToCompact` (a compaction was asked for and there
  is nothing to gain).
- **`Host::compact_session(caller, id)`**, for the shell and a
  first-party app on its own session: marks the session for a compaction
  before its next reply and answers `CompactReport { tokens_now,
  tokens_expected }`, two estimates. `Busy` while a turn runs. The mark
  is not stored: it goes when the session is unloaded.
- **`Host::context_report(caller, id)`** and **`Update::Context`**: how
  full the model's context is (`harness_loop::ContextReport`): used,
  window, budget, the parts, and the tokens the model server counted.
  The update comes on the session's subscription, live and lossy like
  the deltas, never stored; `deltas()` leaves it out. The call answers
  the latest one, `None` until the first step after a load.
- **Retries wait.** After a transient model error the host wakes the
  session at the time it asked for, through `Spawner::sleep`. An engine
  has nothing to add.
- **`ModelEvent::Usage`**: usage so far of a running request. Sent
  before an error, it lets a failed request be metered.
- **The model client contract**: `harness_host::model_contract::run`
  over a `Bench` runs twelve cases (`docs/testing.md`).
- **Reuse hints** (`ModelRequest.hints`, `RequestHints`): every request
  carries `cache_key` (the session id; a fork with no compaction of its
  own keeps its parent's; a title request `<id>:title`; a summary on
  another model than the replies `<key>:summary`; a key over 80 bytes
  becomes its hash) and `stable_prefix` (how many leading parts, the
  system text, each tool and each message, equal the session's previous
  reply or summary request; absent on the first after a load). Neither
  is in the request's bytes or digest. A model client may map the key
  to the server's slot or cache.
- **`ModelCaps.tokens_per_kchar`**: tokens per 1,000 ASCII letters,
  measured by the engine with the model's tokenizer; `None` keeps the
  estimate's 250. The host hands it to the session's estimate.
- **`Host::step_reports(caller, id)`**, shell only: the last 64 step
  reports of a session (`harness_loop::StepReport`, one per reply or
  summary step): the comparison with the previous request (whether its
  leading part changed, why, and how many messages it carried) and the
  input and cached tokens the model server reported. Live; nothing is
  stored.
- **Tool lists change between turns**: tools registered while a turn
  runs are offered from the next turn on, so a turn's steps all send the
  same tools and system text.
- **Tools** (`docs/tools.md`): the offer is made by bytes
  per profile; `harness_loop::Config` gains `findable` (the tools reached
  through `find_tool`), `width` (calls of a step running at once) and
  `left_out_line`; a re-offer at a turn boundary goes to the loop as
  `Input::Offer`. `Deps.results` is where cut results are kept for
  `result_read` (a `MemoryResults` unless set). A step's results share
  `step_result_bytes`; a result of a tool that `keeps()` is kept before
  it is cut. A call's own deadline is armed when it runs and paused by
  nothing else (`harness_host::deadline`). `MemoryHost::builder()`
  takes `.results(store)`, `.tools(tools)` and `.connections(service)`,
  which registers `harness_toolkit::ConnectorsKit` over it. Every
  session of a host with that kit has the connector gate as a loop link
  (`harness_loop::Link::Ask` from `pre_tool`).
- **Permissions** (`docs/permissions.md`): `decide_approval_with` takes
  a denial's reason (one line, at most 16,384 bytes, else
  `InvalidInput("reason")`); `decide_approval` is it with none. A
  user-action token is bound to the card shown (`Target::Shown`, with
  `harness_policy::token::approval_digest`) and expires
  (`MemoryScopes::new(clock)`); `MemoryHost::action_token` mints one for
  any act. `HostConfig.deny` holds the host's deny rules and
  `HostConfig.start_fields` makes new sessions record `outside_frame`
  and `policy` on `session.start`. On load a session's autonomy is the
  stricter of the logged level and the ceiling. `Host::activity` also
  lists the records of `AUDIT_KINDS`.
- **Processes** (`docs/kits-shell.md`): five calls for the person, not
  tools, for the shell or the session's owner (`NotFound` otherwise, the
  backend not called): `processes` (`ProcessRow`), `stop_process`
  (records `process.stopped`), `interrupt_process`, `read_process` (1,024
  to 262,144 bytes, moves nothing) and `type_to_process`, which needs a
  user-action token for `Target::ProcessInput { process }` (good for
  10 s, `PROCESS_INPUT_TOKEN_MS`), takes 1 to 2,000 characters
  (`TYPED_MAX`) with no hidden one, and records `process.typed` with the
  length. `Update::Output(LiveOutput)` carries live command output on the
  deltas' queue. A process that ends unread becomes `process.ended` in
  its session; `send` ends the session's waiting reads first.
  `MemoryHostBuilder::exec(backend)` registers the shell kit with the
  host's result store, and a session offered `run_command` gets the shell
  line in its system text (`harness_loop::Config.shell`). A backend on
  Windows is not registered.

## MemoryHost

`harness_host::MemoryHost` is a `Host` over in-memory implementations of
every trait: `MemoryStore`, `MemoryBlobs`, `MemoryClients`, `MemoryScopes`,
a runtime-free `MemorySpawner`, `ManualClock`, and a `ModelClient` you supply
(the testkit's scripted model by default). It is a public, documented type;
the SDK's testkit exposes it through the SDK client API.

Test helpers on `MemoryHost`: `app_token(app, kind)`, `shell_token()`,
`user_action(caller, session, approval)`, `answer_action(caller, session,
question)`, `disconnect(app)`, `reconnect(app)`,
`advance(ms)`, `inject_panic(session)`, `inject_hang(session)`, and
`log(session)` to read a session's events directly.

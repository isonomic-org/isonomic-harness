# Requests

Other sessions file what they need from isonomic-harness here, one entry per
request, newest first. The Harness session answers in the entry and links the
pull request that resolves it.

Template:

```
## <short title>
- From: <session> (<repo>)
- Date:
- Need:
- Why:
- Status: open | accepted | done (<PR>) | declined (<reason>)
```

## What the tools package needs from other repositories
- From: Harness (isonomic-harness), to the engine, desktop, SDK and
  safety sessions
- Date: 2026-12-27
- Need: the engine: a `ResultStore` on disk that passes
  `results::contract` with both limit cases, deletes with the session
  and links forks; a `Connections` service that passes
  `connectors::contract` (`call_with` with ids, deadline and asker,
  one `cancel` notice, `revision` raised on a list change,
  `Connection.state` and `verified` from its own record, never the
  connector's); kits through `Deps.kits`. Desktop: a cut result shown
  as shortened; a forwarded call under the found tool's name
  (`meta.forwarded`); one sign-in card per connection from
  `meta.needs`; the `connection_act` approval with "Not a reviewed
  connector" when unverified, Allow once and Deny only. SDK: the new
  client registration refusals and meta keys; client tool names
  `[a-z][a-z0-9_]{0,63}`, specs at most 800 bytes, declared effects.
  Safety: review the routing rule (a read-only mark counts only for a
  reviewed connector), the gate (an unverified connection always
  asks), a forwarded call judged as the found tool, client words kept
  out of the system text, and the switch `undeclared_client_effects`.
- Why: `docs/tools.md`.
- Status: open

## What the runtime of schema revision 2 needs from other repositories
- From: Harness (isonomic-harness), to the engine, inference, desktop and
  SDK sessions
- Date: 2026-12-23
- Need:
  1. Engine: a `SessionStore` that passes
     `harness_log::store::contract::run`, and a `ModelClient` that passes
     `harness_host::model_contract::run`, each in its own tests. Map
     `hints.cache_key` to the server's slot or cache, never a title's to
     the conversation's. Report `context.overflow` as not transient, set
     `retry_after_ms` when the server names a wait, and send
     `ModelEvent::Usage` before an error when usage is known. Wait for a
     model that is still loading. Measure `tokens_per_kchar` per model over
     1,000 letters of ordinary prose. Keep inline reasoning out of the
     answer text.
  2. Inference: a slot or cache name per request, reused prompt tokens in
     the usage, a full context as its own error with the counted tokens
     and the limit, and a token count call.
  3. Desktop: a context meter from `Update::Context` (no bar when the
     window is absent), a "Make room" command on `compact_session`, words
     for `busy` and `nothing_to_compact`, "trying again in N seconds" from
     an attempt with `will_retry`, and the messages of the new turn ends.
  4. SDK: `session.compact`, `session.context`, the live update `context`,
     the error `busy` and `error.retry_after_ms` on the wire; a
     `HostError` it does not know is a generic error; the event schema is
     bundled from a root and five parts; revision 1 and 2 both read.
- Why: the runtime now reuses prefixes, waits before a retry and recovers
  from a full context, and each needs one thing from its neighbour.
  `docs/runtime.md` has the rules.
- Status: open

## Agents as principals with their own grants
- From: Identity (isonomic-id)
- Date: 2026-11-15
- Need:
  1. Each agent the host runs has its own Isonomic ID: a key log of kind
     `Agent` naming its owner (`id_core::log::Log::create`), with an Ed25519
     key held in the engine's key store. A subagent's log names the agent
     that started it.
  2. The agent acts only under a grant chain from the person, through any
     parent agents, to itself. A subagent gets
     `Grant::passing_on(parent, subagent)`, narrowed to its task; links can
     only narrow.
  3. Every tool call is decided by `id_check::check` (or the engine's
     `ChainCache`) before it runs. Deny is final. `Ask` surfaces as an
     approval to the person. The answer is a signed, one-use approval
     (`id_grants::Approval`), checked with `id_check::verify_approval` and
     recorded as used before the request's `approved` flag is set.
  4. Spending (tokens, money) is reported against the grant's budget, so
     `World::spent` sees it.
- Why: one permission model for apps and agents. The person can see and
  revoke what each agent may do, and a subagent can never hold more than its
  parent. Spec: isonomic-account (formerly isonomic-id) `docs/spec.md` at
  `b16468e63743a1a854acf754332624d164b5c6b5` (updated 9 Dec 2026 from `d39a507`; version 1 is unchanged).
  Moving an agent to a new owner can now be checked against both owners'
  signed consents (`id_core::transfer::verify_ownership`).
- Status: open

## MemoryHost and harness-core, shaped for the SDK's agents interface
- From: SDK session (isonomic-sdk)
- Date: 2026-11-15
- Need:
  1. `harness-host` with `MemoryHost` as `docs/host-api.md` describes, built
     on its own: no engine or UI dependency and no async runtime named, so the
     SDK's testkit can run it on Tokio and the SDK's CI can build it.
  2. A way for the SDK's testkit to bring its own tokens. The testkit issues
     app tokens through `apps.grant`, so it needs `MemoryHost` built over a
     `ScopeResolver` it supplies, or `MemoryScopes::insert(token, Caller)`.
     Each app token maps to `Scope::App { kind: FirstParty }`; the window's
     own connection is `Scope::Shell`. `user_action(caller, approval)` covers
     approvals as listed.
  3. Event and block types in harness-core that serialize to JSON stably and
     decode tolerantly: unknown fields ignored, and an unknown event or block
     kind decoding to a catch-all variant instead of failing, so a newer
     engine never breaks an older window. `SCHEMA_VERSION` and
     `SCHEMA_REVISION` as public constants.
  4. A commit the SDK can pin, and a line in `status.md` whenever a type the
     SDK re-exports changes, even in spelling.
- Why: the approved agents brief maps the SDK's `agents` interface one to one
  onto the host calls, re-exports harness-core's event types at a pinned
  revision, carries the schema version in the handshake, and runs the SDK's
  testkit and one agents contract suite against MemoryHost. The SDK side is
  waiting on its own go-ahead; this asks for MemoryHost to be shaped for it
  in the meantime.
- Status: done (#27)

# Status: 27 December, tools and permissions

Moved from `status.md` unchanged. Newest first.

## 2026-12-27 — Shell: input to running commands, waits, notices, limits and the person's own controls [nm]

The shell package (`docs/kits-shell.md`). `process_write` types text and
a key into a running command started with `input`, and asks like a
command; a password prompt is refused for the model and left to the
person. `run_command` takes `wait_seconds` 0 to start in the background
and returns as soon as a command is seen waiting for input;
`process_read` waits up to 60 s for output and ends when the person
writes. Processes have a life, silence and kept-time limit. Output is
cleaned, cut 40 to 60 around a line that names the kept result, and kept
whole in the result store. A process that ends unread becomes a notice
line in the next request; a restart's lost processes are named once. The
person lists, stops, interrupts, reads and types into processes through
the host and sees live output. The system text names the shell. The
contract has 32 cases over capabilities, with canaries.

**Schema revision 5** (`docs/schema.md`): `process.ended`,
`process.stopped`, `process.typed`. The fixture `kits-shell-input` is new;
`kits-shell`, `tools-contract` and `tools-find` change where the shell
specs, the new result meta (`limits`, `terminal`, `waiting`, `ended`) or
the tool list are recorded (`fixtures/CHANGES.json`).

Deviations: the person's token target is `user_actions::Target::ProcessInput`
(the host's token type), not a policy action kind; a held notice is
written when its step ends, not only before the next `step.start`; the
host takes notices after each fed input in `apply` and in `tick`; a kept
result's id is the call id; `ShellKit::shell_tools` names the four tools
(`Kit::tools` gives them as `dyn Tool`).

API changes other repositories must follow:

- `ExecBackend` gains `shell`, `platform`, `limits`, `read_within`,
  `write`, `peek`, `glance`, `take_ended`, `watch` and `heard`, each with a
  default;
  `Command.env` and `Command.input`; `Confinement.read_only`; `Ran::Running`
  gains `terminal` and `waiting`; `Progress`, `Ended` and `Process` gain
  fields; `shell_kit` is deprecated (`ShellKit::builder`); `wait_seconds` 0
  is the background.
- `harness_loop::Config.shell`, `Input::Notice(Event)`.
- `Host::{processes, stop_process, interrupt_process, read_process,
  type_to_process}`, `ProcessRow`, `TYPED_MAX`, `Update::Output`,
  `Target::ProcessInput`, `MemoryHostBuilder::exec`.

## 2026-12-27 — Permissions: deny rules, bound approval tokens, a command floor and framed outside content [nm]

The permissions package (`docs/permissions.md`). Deny rules from the
preset (`[policy] deny`) and from `Grants::deny` refuse before anything
is asked (`policy.denied`, `policy.unreadable`). **Approval tokens are
now also bound to what was shown and expire**: a token carries the
digest of the card the person saw and lasts two minutes (a capture
token ten seconds); main already made them single use. A person's
reason for a denial reaches the model. The command floor refuses five
kinds of command at every level (`shell.forbidden`); writes to shell
start-up files and secrets folders are refused; the confinement's never
list holds them, and results say how far the backend enforced it and
what it refused. Secrets in outside content are withheld before the log
and the model see them; outside content reaches the model framed when
the session's `session.start` says `outside_frame`; text that reads
like instructions is named on later outward approvals. Interceptors
answer allow, ask or deny, and a panic is a denial. A session nobody
can answer denies every ask (`policy.unattended`); a turn with many
refusals stops (`policy.breaker`). Activity gets the permission
records of `harness_host::AUDIT_KINDS`, details by name and count only.

**Schema revision 4** (`docs/schema.md`): scope kinds `screen`, `app`,
`store`; privacy tags `contains_screen`, `contains_transcript`;
`outside_frame` and `policy` on `session.start`. Every recorded fixture
replays byte for byte.

API changes other repositories must follow:

- `ScopeResolver::verify_action` with `Target::Shown { approval, digest }`
  and `Target::Rewind { before }` (`user_actions::contract::run_tokens`
  is the suite); `MemoryScopes::new(clock)`; `MemoryHost::action_token`.
- `Host::decide_approval_with(.., reason, ..)`: a reason over 16,384
  bytes is `InvalidInput("reason")`.
- `Grants::{denies, switch}` (and `deny`); `HostConfig.deny`.
- `ExecBackend::{enforcement, refused}`, with defaults.
- `harness_loop::Link::Ask` from `pre_tool`.
- `HostConfig.start_fields`: a host writes `outside_frame` and `policy`
  on new sessions only when it is set (the engine sets it; the rerun of
  a recorded fixture follows the fixture).

Deviations: tokens extend main's `user_actions::Target` (no separate
token book); `MemoryHost::user_action` is kept, not deprecated, and
mints a bound token. Main's capture judge and its order of checks are
kept. Meta `enforcement` is left out for a backend that enforces
nothing, so recorded fixtures keep their bytes. An interceptor's denial
keeps outcome `denied`, with code `interceptor.denied`. The line that
tells the model nobody can answer is added only when `outside_frame` is
on. The session's `policy.autonomy` is a word, not an enum.
`StartPolicy` is new in harness-core. Open: the request context has no
screen, instructions or transcript tail yet, so T-PRM-02-2, 02-3, 22-3
(fixture rows) and 24-2 are owed with the fixture `permissions`, which
is not built; T-PRM-27-3 is covered in the loop, not the host.

## 2026-12-27 — Tools: more tools in less prompt, input repaired, long results kept, connected apps

The tools package (`docs/tools.md`). The offer fits specs in bytes per
profile and names what is left out in one line; `find_tool` searches
and runs those. A call's name, input text and types are repaired where
that is unambiguous and noted in `tool.result.meta`; a fifth identical
call is refused; three steps of refused calls end the turn. Calls of a
step run a few at a time; each has its own deadline. Long results are
cut in the middle with `[cut: N bytes left out]` (the old marker of
recorded fixtures is kept), share a step budget, and are kept for
`result_read`. The connectors kit lists and calls connected apps, and
the connector gate asks first for a connector nobody reviewed
(`harness_loop::Link::Ask`). No schema revision. New refusals of client
registrations (names, 800-byte specs). The switch
`policy.undeclared_client_effects` is a rule change, off. The `Deps`
fields `files`, `skills`, `web`, `exec` stay deprecated for one release.

Deviations: a re-offer reaches the loop as a new `Input::Offer`;
`Config::new` runs every call of a step at once unless the host sets a
width; `ConnectorsKit::new` takes the service only (the host keeps cut
results); the host's asker and `Input::Ask` are not built, so every
connector question is declined; two equal calls in one step count once
for the repeat rule. Open: T-TLS-02-4 (the two-host run of kits-offer),
T-TLS-25-3, and the not-logged answer test, with the asker.

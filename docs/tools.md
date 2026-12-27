# Tools: the offer, a call's way in, its result, and connected apps

How the harness hands tools to the model and takes their calls back.
`docs/kits.md` covers kits, grants and the verdict table; this page
covers what is the same for every tool. No schema revision changes:
every new value is a meta key, a result text or an error code.

## The offer

A session's tools are chosen once, when it is created or loaded, and
again at a turn boundary when a kit's `revision()` moved
(`harness_host::offer`). The loop holds the list a turn started with
until the turn ends, so no `step.start.tools` changes inside a turn.

1. The kit filters and count of `docs/kits.md` pick the kit tools.
2. Byte admission (`harness_core::offer::admit_split`) fits the specs
   in `Offer.spec_bytes` of the profile: Intel 2,048, standard 6,144,
   high 12,288. Classes go in order: `result_read`, kit core tools,
   tools the preset allows, the other kit tools, skill tools, client
   tools. `find_tool` counts 320 bytes and is offered when anything is
   left out. Ask tools are outside the bytes; their count bounds them.
3. The offered list is sorted by name, then `result_read` and
   `find_tool` follow the last engine tool.
4. What did not fit is *findable*: the registry keeps it, the model
   reaches it through `find_tool`, and the tools section of the system
   text ends with one line: `More tools through find_tool: a, b, c.`
   On Intel the line holds names only, within 240 bytes; elsewhere
   `name (summary)`, within 1,024 bytes. A client tool's words never
   enter the system text.

Parallel calls of one step run a few at a time: 2 on Intel, 4 on
standard, 8 on high (`Config.width`). The rest wait, already approved.

## A call's way in

Each call of a reply goes through these steps, in order
(`harness_loop::calls`):

| Step | What happens | Result when refused |
| --- | --- | --- |
| Too many | past the step's limit | `tool.too_many` |
| Cut reply | the reply stopped at its limit and the input is incomplete | `tool.cut` |
| Name | a spelling of an offered name is repaired (`meta.named` holds what was written); else unknown | `tool.unknown`, with up to two near names and a `find_tool` pointer for a findable one |
| Input text | fences and trailing commas are taken off (`meta.repaired`) | `tool.input`, or `tool.cut` for text that ends early |
| `find_tool` | `query` searches the findable tools; `use` and `input` run one (`meta.forwarded`) | `tool.input` |
| Coerce | unambiguous type mistakes repaired (`meta.coerced` lists the fields) | — |
| Guard | the schema; an engine tool takes no field its schema does not name | `tool.input` |
| Repeat | a fifth identical call in a row | `tool.repeat` |
| Policy | the verdict table | denied, or an approval |

The logged `tool.call` holds what the model wrote; the run call holds
the found tool and the coerced input. Three steps in a row whose calls
are all refused end the turn (`loop.bad_calls`).

### Calls written as text

A small model sometimes writes a call in its reply text instead of
making it. Before a reply step's reply is recorded, such calls are
taken out of its text (`harness_tools::repair::text_calls`) and added
after the step's own calls, so the person never sees call syntax:

- Outside Markdown code, a `<tool_call>` block, or a `<function=`
  block with no wrapper, is a call. Its body is read in the tagged form
  (`<function=name><parameter=key>value</parameter></function>`: a
  value that is a JSON object or array is one, any other is text for
  coercion) or as `{"name": .., "arguments": ..}` (`parameters` too;
  arguments as an object or its JSON text; fences and commas repaired
  as above). A block that is not closed runs to the end of the reply.
- A reply that is nothing but one such object, fenced or not, with no
  other key, is a call when its name is an offered tool's.
- Code, fenced or inline, is never read: a reply that shows the tags
  in code is shown as written. A fence opens with three or more
  backticks or tildes and closes with a line of at least as many of the
  same; an inline span closes with a run of as many backticks. A lone
  backtick is not code.

Each goes through the steps above; its result's `meta.repaired` is
`text`. One whose name or input cannot be read is logged under its
name, or `tool_call`, with `input_raw`, and answered `tool.input`; any
refusal of one says to make calls as calls. The recorded reply keeps
the rest of the text and its stream; a block left blank is dropped.
Calls at the end of a block take the white space before them; any other
takes the white space after it.

While the reply streams, only text that every reading of the finished
reply keeps is shown (`harness_tools::LiveText`): nothing while the reply
could still be one call object (it starts with `{`, or a fence and `{`,
until its first key is not `name`, `arguments` or `parameters`), text
up to a call or a tag that could open one and on again after a call that
ended, and white space at the end only once text follows it. So what was
shown is always the start of the recorded text, and the rest is sent
when the reply ends. The reading goes on from where it stopped, so a
long reply in small pieces costs time in its length.

A re-run from the log (`harness_host::rerun::derive`) gives a call whose
result has `meta.repaired` `text` back to the loop as reply text (as
written when it could not be read, else in tags with its name and
input), placed where reading it out again leaves the recorded text, so
the re-run reads and answers it as the session did.

`find_tool {query}` answers one line per hit, `name: description;
fields: f type required, g type`, then `Run one with use and input.`
A forwarded call is judged under the found tool's effects, as if it
were called directly.

## Deadlines

A call's deadline is armed when it starts to run, never while it waits
for an approval: its tool's own `timeout_ms`, else 30 s for
`result_read` and a kit tool that only reads, 60 s for a connection
tool; other calls have none of their own and fall to the host's hang
watch. At the deadline the call is
told to stop; it times out when it settles or 2 s later, as
`tool.timeout`: `<tool> did not finish in <N> s and was stopped.` and
`Nothing was changed.` for a tool that only reads, else `It may or may
not have had an effect.` A connection call's own deadline is the one
the engine sets for its connection, held to 1 s to 10 min. An answer the
tool gives after its timeout is dropped: it is not kept and takes none
of the step's bytes.

## A long result

A text result over its cap keeps its head and tail, three quarters and
one quarter, cut at line ends, with one line between them:
`[cut: N bytes left out]`. A step's results share one budget: each
takes at most what is left of the step's `step_result_bytes`, reserved
at once so results that end together never share the same room. A tool
whose results are kept (`Tool::keeps`) puts the whole text in the
host's `ResultStore` first, and its marker says
`[cut: N bytes left out; kept as call <id>; use result_read]`.
`result_read {call, part, find}` reads a kept result a part at a time
or its lines holding some text, in the calling session only; another
session's call is `result.unknown`. A fork reads what its parent kept
for the calls its history holds, and nothing kept for a later one.

## Client tools

An app's call waits until its answer time (`policy.client_timeout_ms`)
and times out as `client.timeout`; an app that is gone times its calls
out at its own deadline as `client.gone`. Client tools take part in byte
admission like any other; one over the budget is findable.

## Connected apps

The connectors kit (`harness_toolkit::ConnectorsKit`) offers
`connections`, `connection_read` and `connection_act` when
`Connections::offered(owner)` is true. It fetches the owner's
connections and operations once a turn and answers the listing, every
call of the turn and the connector gate from that snapshot. The host has
it taken when a reply makes its first call of `connection_act`, directly
or through `find_tool`, before that call is read, within the 60 s
connection deadline; the text before it streams without waiting. A
fetch that fails or runs out leaves no view, and the gate asks. A reply
that calls no connector fetches nothing. A fetch that started before the
held snapshot's never replaces it. It is never logged.

`connections` answers one header per connection, `handle: label
[state]` (`ready`, `needs sign-in` or `offline`, and `, unverified`
for a connector the engine does not vouch for), and one line per
operation, `handle.operation (read|act): description; fields: ...`.
Descriptions are made one line of at most 160 characters. The list is
paged at line ends to the result cap; a part that is not the last ends
`part P of N; give part P+1 for more`.

A call is checked before the service sees it: the handle, the
operation (exact, or the one name that differs by case, hyphen or
underscore), the routing, the state, then the input against the
operation's schema. `connection_read` takes only the operations of a
verified connection marked read-only; `connection_act` takes the rest.
A connection that needs sign-in or is offline is not called. The
result's meta is `{connection, label, operation}`; with sign-in needed
`{connection, label, needs: "sign_in"}`. A service error gets the
prefix `connection.` and its message cut to 500 bytes.

Everything a connector says is outside content: listing and calling
set both session flags, so an outward call after them asks under the
three-flag rule. The host adds one link per session, the connector
gate: a `connection_act` call, direct or forwarded, to a connection
that is unverified or not in this turn's snapshot answers
`Link::Ask`, so even under trusted autonomy it is asked first.

A service may ask the person a question during a call through
`ConnCall.asker`. `admit_form` declines unasked a form of more than 4
fields, a nested field, a choice of more than 8 options, or nothing to
answer. Until the host's asker is built, no session has one: every
question is declined and the call fails as `connection.declined`.

## Tests

`harness-tools/tests` (`repair.rs`, `text_calls.rs`, `text_live.rs`, `coerce.rs`,
`guard_fields.rs`, `find.rs`, `cut.rs`, `client.rs`, `batches.rs`,
`results.rs`); `harness-loop/tests` (`bad_calls.rs`, `text_calls.rs`,
`forward.rs`, `repeat_refusal.rs`, `width.rs`); `harness-host/tests`
(`offer_bytes.rs`, `deadlines.rs`, `cancel_races.rs`,
`kept_results.rs`, `connectors.rs`, `rerun_text.rs`); `harness-toolkit/tests/connectors.rs`
with the connections suite (`connectors::contract`, 9 cases) over
`ScriptedConnections`; the
fixtures `tools-contract`, `tools-coerce` and `tools-find`.

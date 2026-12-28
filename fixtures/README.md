# Recorded fixtures

Session logs in the JSONL interchange format (see `docs/schema.md`), schema
v1. Regenerate with `cargo xtask fixtures`; the tests fail if a committed
file or `MANIFEST.json` differs from the generator.

| Fixture | Sessions | Contents |
| --- | --- | --- |
| `chat-basic` | 3 | Three prompts, streaming, reasoning, a model title, a stop then continue, a refusal, a saved memory (a `memory_ref` result and a `memory` event), and two forks after turn 1 (an edited prompt and a regenerated reply), so three siblings share that boundary |
| `tool-heavy` | 1 | Intel profile: a transient model error retried, three parallel calls with one failing, a long result cut by the tool's output limit, an artifact created then updated, a heuristic title |
| `approval` | 1 | An outward action approved in the shell's sheet, one denied by the owning app, an ambiguous answer treated as a denial, an ask-user question answered; location opted in |
| `autonomous-run` | 2 | Two scheduled wakes; compaction that trims two long results and summarizes day 1; a fake delegated child session; a step-budget stop |
| `long-thread` | 1 | Exactly 10,000 events. Generated, not committed (about 2 MB); its size and digest are in `MANIFEST.json` |
| `kits-files-read` | 1 | The files kit's read tools under read grants: the linked folders and a folder listed, a file read in two pages, names and text searched, and a path outside the links, a climbing path, a file that is not text and a missing file as results |
| `kits-files-write` | 1 | The files kit's changing tools under ask-first grants: an edit approved for the session, then four changes in that folder without asking; a read-only folder, an ambiguous find and a move onto a file as results; another folder asks again and is denied; a change that cannot be undone offers once only, and the next one there asks again |
| `kits-shell` | 1 | The shell kit on the person's machine: a command asks under the code rule, runs and sets both session flags; the next asks under the three-flag rule, is marked as a recursive delete and is denied; a command that outlives its wait becomes a process, read twice and stopped without asking; a command the person stops has one result, cancelled. Every request shows the whole command and offers once only |
| `kits-web` | 1 | The web kit under the web grant: a search and a page read run; a private address and a redirect to one are refused as results; after a file read sets the private flag, a page read asks under the three-flag rule, offers once only and is allowed; a search asks the same way and is denied |
| `kits-browser` | 1 | The browser kit under the web grant: a page opened and read without asking; an action asks with the site, the element and the text, and is allowed for the session on that site; its result is what changed on the page; three more actions there run, the last leading to another site; an action there asks again and is denied; the page is closed |
| `asks` | 1 | Ask widgets (`docs/ask.md`): `ask_user` as a single pick, a multiple pick, text only and skipped; `ask_form`, `ask_decisions`, `ask_time_slot` and `ask_period` answered; a malformed `ask_form` retried; one refused twice and asked in words; an ask open across a disconnect and answered after; one that times out; one left for a new message (`moved_on`); an unreadable answer |
| `components` | 1 | An app that offers three show components, two ask components and its catalog (`docs/components.md`): the set on `session.start`, the catalog as the system prompt's last section, only those components offered; four display calls in one turn, the fourth over the turn's limit (`display.limit`) and shown as its text; two asks answered and a third refused (`ask.limit`, "Ask in words instead."), so the model asks in words |
| `skills-basic` | 1 | Intel profile, with skills offered: the catalog as the system prompt's last section (eight lines, three skills left to search); a skill loaded; a long one loaded in two parts and one of its files shown; a skill whose kit is not offered refused as a result; a search, and the skill it found loaded; a save that asks with the whole text, offers once only and is denied, so nothing is saved |
| `client-gone` | 1 | A client tool whose app is gone: awaiting client, a 30-second timeout as a readable failure, then active again on reconnect |
| `faults-model` | 1 | Intel profile on the built-in `test` preset, so the title is the heuristic one: a stream closed after partial text and retried (the partial text stays in the attempt); a server that cannot be reached, then one that is busy, then a call to `now`; a call whose input is not JSON, answered by the loop; three server errors that fail the step and the turn; a reply cut at its token limit. Written exactly as the loop writes it, and re-run from its own log |
| `memory` | 2 | A memory saved on the person's words (a `memory_ref` result and a `memory` event), carried by a later session's context record, then forgotten with a `memory` delete; replayed, the later request has the memory redacted |
| `summary-prefix` | 1 | Standard profile on the built-in `test` preset (budget 2,000 tokens): two long clock lists trimmed when a turn passes the budget, then a summary step on the conversation's own prefix whose summary carries the person's two messages word for word; then two summary replies that are not kept (one cut at its token limit, one empty), so the guard turns summary steps off. The model server's reported usage anchors the estimate. Written exactly as the loop writes it (header revision 2), and re-run from its own log |
| `retry-overflow` | 1 | Intel profile on the built-in `test` preset: a rate limit whose model server asks for a 3,000 ms wait, and the retry after it; then, twice, a request the model server finds longer than its context: the attempt, the failed step, the window shrunk to 85 and then 70 percent, the older clock list trimmed and a new reply step, not counted against the step limit, that answers. Written exactly as the loop writes it (header revision 2), and re-run from its own log |
| `wrap-up` | 1 | Intel profile on an app's own preset, `three-steps` (the built-in `test` preset with a step limit of 3 and `limits.wrap_up` on): three steps of one call each, the notice, a closing answer whose call is refused with `tool.not_now`, the turn ended by its step budget, and a second turn whose request still holds the notice. Written exactly as the loop writes it, and checked against the loop by a test |
| `compact-request` | 1 | Intel profile on the built-in `test` preset: twelve short turns under the budget, two with a long clock list; then a compaction the person asked for trims the oldest list before the next turn's first step, whose call is still open at the end. Written exactly as the loop writes it, and checked against the loop by a test |
| `dictation` | 3 | The capture events (header revision 3). Dictations: one typed into another app, with a word written the person's way; one not typed because the person had moved on, its text kept; one thrown away; one with nothing to type; two interrupted by an engine stop, while listening and while typing. Then a chat where the person speaks a message while a reply is written: capture events inside a turn, in no request. Then a meeting with two sources that ran to its limit |
| `tools-contract` | 1 | Standard profile on an app's own preset, `code`, with the shell kit: one command asked and allowed, whose result's meta holds `exit_code` 3 beside its scope, then an answer. No model request rebuilt from the log holds the meta |
| `tools-coerce` | 1 | Standard profile with the files kit and the prompt of `code`: `read_file` called with `"lines":"5"`, run with 5 and its meta `coerced: ["lines"]`, the next request showing the input as the model wrote it; then a call named `ReadFile`, repaired to `read_file` with `meta.named` |
| `tools-find` | 1 | Intel profile on an app's own preset, `code`, with the files and shell kits and every grant: four tools and `find_tool` offered, the system text ending with the line naming the seven left out; a search, then `write_file` and, in a second turn, `edit_file` run through `find_tool`, each asked under the found tool's effects with `meta.forwarded`. The tool list is given once and never changes |
| `files-guard` | 1 | Standard profile with read and write grants on Design: `Design/a.md` read in full, whose result meta tells its version and the lines shown; the next turn replaces it whole, allowed because the log shows that full read, with the change's counts and diff in the meta |
| `files-attachment` | 1 | No folder linked: a message with `report.txt` attached (10,000 bytes of text), which the request names as `Attached: Attachments/report.txt (text, 10000 bytes). Read it with read_file.` instead of holding its text; only the three read tools are offered, and the model reads it from the session's `Attachments` folder in two pages, then answers |
| `reply-cut` | 1 | Intel profile on the built-in `test` preset (header revision 7): a reply saved twice as it streams (`assistant.partial`), then replaced by its `assistant`; a second reply saved once before the engine is killed, sealed on restart from that save as `interrupted` (the words after the save are lost, the saved ones kept), the turn `interrupted`; then a continue that extends it. Written exactly as the loop writes it, and checked against the loop by a test |
| `web-chosen` | 1 | The person names an address and the model reads it: the result's meta says `chosen_by: "person"`, so the site's crawler rules do not apply, and that holds when the log is loaded again |
| `browser-control` | 1 | A page asks for a sign in; the person takes it over and hands it back signed in, which the log records as `browser.person_control` and no request shows; reading the signed-in page reads private data, so the next action asks under the three-flag rule and is allowed once |
| `browser-views` | 1 | One turn of seven steps that opens two pages and reads them again and again; the older views of a page are what compaction trims first, to their head |
| `memory-context` | 2 | An earlier session saves two entries; the next places them as a block once, a save in its second turn adds no block |
| `memory-forget` | 2 | An earlier session saves two entries; the next places them, a search lists them as references, and one is forgotten |
| `session-search-this` | 1 | Eight turns: a word in turn 2, a summary compaction in turn 7, and in turn 8 `session_search` with `session: "this"` reads that word back from the log |
| `lists` | 1 | On the built-in `test` preset: `todo` adds two items, starts the first and checks it off; `plan` records two steps, and a plan with no steps is refused, so the recorded plan stays |
| `lists-compacted` | 1 | Thirteen short turns on the built-in `test` preset with one open to-do item: a summary step after turn 6 whose kept summary ends with the `Open items:` block the harness writes, and twelve reply steps after the list call, the stale list notice before the next one |
| `rewind` | 2 | Header revision 10: a second turn writes `Design/b.txt` (result meta `pre_image`, `created`, `added`); then the person rewinds to before that turn in mode `both`: a fork with reason `rewind` whose `session.rewind` names the call put back |
| `delegate-basic` | 1 | Header revision 10: the person asks where a port is set; the model calls `delegate_task {task, title}`; the call's result is the three lines of a finished helper, with meta `child`, `steps`, `usage`, `stop` and `needed_person`; the model answers from it |
| `delegate-child` | 1 | The helper of `delegate-basic`: `session.start` of class `delegated` at depth 1 with `parent` naming that call, on the built-in `delegate` preset; the task as a `user` event in a turn of cause `delegate`; `read_file` on two files; the report. No request holds the parent's first user text |

`display` and `asks` each hold a turn over the per-turn limits (four
widgets shown; four asks answered), as a host before those limits
recorded it; readers still meet such logs, so the files keep their bytes.

Every fixture validates against the JSON Schema, round-trips through the
Rust types byte for byte, and together they cover every event type.

Until harness-loop lands, the fixtures are scripted with the testkit's
recorder in exactly the order the loop will produce. When it lands,
`cargo xtask fixtures` records them from scripted runs of the real loop;
any difference is reviewed in that pull request, and the shapes stay
within schema v1.

`CHANGES.json` is the change ledger, append-only: one entry
`{fixture, digest, release, reason}` per change to a committed fixture's
bytes, the last entry naming a fixture carrying the digest `MANIFEST.json`
has for it (`harness_testkit::ledger`). A change that rewrites a fixture
appends one entry per fixture it changed, saying why.

`REQUESTS.json` holds each fixture's combined request digest: `fnv1a64`
of its request digests joined by line breaks, sessions in id order and
steps in log order. `cargo xtask replay` fails on a fixture whose requests
no longer rebuild to it and names both digests; `cargo xtask replay
--write` rewrites the file. A change that adds a fixture or changes how
requests are built runs it and says why.

`RERUN.json` lists the fixtures `cargo xtask replay --rerun` does not run
again, each with its reason: `{"skip":[{fixture, reason}]}`. The re-run
drives a fresh in-memory host from the fixture's own log, with the person's
inputs, the model's replies and the engine tools' results as logged, and
compares the two logs line by line without times and ids. A log names its
preset only by id and version, so only a session on a built-in preset at a
version the harness ships can run again. A listed fixture that re-runs
cleanly fails the command, and a new fixture is never listed.

From Rust, use `harness_testkit::fixtures::{all, by_name, long_thread}`.

# Isonomic Skills

A skill is a folder that teaches an agent one kind of task, in the open
skill format (R16) without changes: a `SKILL.md` with a short header and
instructions, and optional `scripts/`, `references/` and `assets/`. The
loader, the catalog and the tools are the crate `harness-skills`, which has
no I/O. The store (the three roots, hashes, review) is the engine's.
Deviations from the references are in `docs/kits-deviations-skills.md`.

**A skill is data, never authority.** Nothing a skill carries changes a
verdict, a grant, a budget, a preset or an offered tool. `allowed-tools` is
read as text and used for nothing. The skill tools have no effect and no
scope, and a skill's text reaches the model only as a system prompt section
and as tool results.

One thing follows from where a skill comes from, never from what it says.
A personal skill was written or imported from outside Isonomic, so a tool
result that carries its text (a `skill_view` of it, a refusal that quotes
it, or a `skill_search` that returns its summary) sets the session's
untrusted flag, as the result of a tool that ingests untrusted content
does. The result's `meta` names the root (`root`, or `roots` for a
search), and the loop reads it there, live and from the log. This can only
add an approval. The catalog section itself does not set the flag.

## The header

`harness_skills::header::read` splits `SKILL.md` at its `---` lines (not
indented) and reads the header; `Header::problems(folder)` lists every rule of the format
it breaks:

- only `name`, `description`, `license`, `compatibility`, `metadata` and
  `allowed-tools`; `name` and `description` are required;
- `name`: 1 to 64 characters of `a` to `z`, `0` to `9` and hyphens, no
  hyphen first or last, no two in a row, the same as the skill's folder
  (`harness_core::skills::name_problems`), and not `bundled`, `app` or
  `personal`, which a preset reads as roots;
- `description`: 1 to 1024 characters; `compatibility`: 1 to 500;
- `metadata`: a mapping of text keys to text values.

The reader takes the part of YAML the format uses: `key: value` lines with
plain, quoted, `|` or `>` values, and one nested mapping. Lists, flow
collections, anchors, aliases, tags, a key given twice, tab indentation and
headers over 16 KiB are refused. A skill that does not pass is not offered.

Three metadata keys are read: `isonomic-summary` (the catalog line; cut
from the description when missing; at most 160 characters),
`isonomic-kits` (kit names separated by spaces) and `version`.

## The catalog

`catalog::load` reads the store's enabled skills; of two with one name the
higher root wins (personal, then app, then bundled). `catalog::build`
chooses for one session:

1. the preset's `[skills] use` admits a skill by its root or by its name;
   an entry that is a root's name is the root, never a skill;
2. a skill is offered only when every kit it needs has a tool in the
   session;
3. the order is: skills the preset names, in its order; pinned skills; the
   most recently used; then by name;
4. the first `skill_entries` are put on lines, `- name: summary`, in at
   most `skill_bytes` for the whole section (`harness_core::offer`: Intel
   8 and 600, standard 24 and 2 KiB, high 48 and 4 KiB; low, no profile,
   the smallest model and a model that calls no tools get nothing). When
   the lines do not fit in full, every name stays and the room left is
   shared between the summaries a character at a time; if the names alone
   do not fit, as many as fit. A closing line counts the offered skills
   that are not on a line and is charged to the budget.

The section is the last one of `system(preset)`, after the preset's own
sections. Its id, `skills`, is the harness's: a preset may not use it. The
catalog is built once, when the session is created (and again if the host
restarts and loads the session), so the cached prompt survives.

## The tools

Specified in `harness_core::skills`, beside the kit specs. They sit outside
the kit tool budget and cannot be named in `tools.allow`.

| Tool | Input | Result | Offered |
| --- | --- | --- | --- |
| `skill_view` | `name`, `file`, `part` | The instructions, or a file under `references/` or `assets/`, in parts that fit the result cap. The first line names the skill, its root, the part and the next part; the last part of the instructions lists the files | With a catalog |
| `skill_search` | `query` | Up to five offered skills whose name, summary or description holds the query's words, best first | When the catalog leaves offered skills off its lines |

A summary and a description go into the prompt on one line with control
characters left out. A file name is at most 256 bytes, and the tool checks
it and the store's list of files itself, whatever the store does. Under a
result cap of 1024 bytes the tools refuse. Loading a skill's instructions
tells the store the time (`used`), which the offer order needs: the
engine's store must take that write from a tool that has no effect.

A load is judged as the call runs: the skill must be one the session was
offered, still enabled, still valid, and still need only offered kits. A
script is never shown; it is run with a command. The result's `meta`
records `skill`, `root`, `hash`, `part`, `parts`, and `version` and `file`
when there is one. Error codes: `skills.not_found`, `skills.file`,
`skills.no_file`, `skills.part`, `skills.invalid`, `skills.unavailable`.
With no skill offered there is no section and neither tool.

## The store and the host

`SkillStore` answers for one app: `enabled`, `skill`, `files`, `read`,
`used`. A skill that is off, a personal skill not yet approved and another
app's skills do not exist. `MemorySkills` is the fake; `store::contract`
is the suite both the fake and the engine's store run.

`Deps.skills` is the host's optional skill store. A host given one
registers the two tools; a new interactive session whose preset has
`[skills] use` gets the catalog and the tools. A fork is offered what its
parent is; a purge forgets.

```toml
[skills]
use = ["bundled"]   # roots (bundled, app, personal) and skill names
save = false        # for skill_save, which is not built yet
```

## Tests

- Every rule and every example of the format (`tests/format.rs`); R16's
  validator and parser cases and R1's parser, render and selection cases
  (`tests/parity/`); the reader on hostile input (`tests/reader_fuzz.rs`).
- The catalog budget, kits, order and paging over generated cases
  (`tests/properties.rs`); what `use` admits (`tests/selection.rs`); the
  tools (`tests/tools.rs`), and their own checks against a store that
  makes none (`tests/tool_checks.rs`); the contract
  (`tests/contract.rs`); the skills-basic fixture replayed
  (`tests/fixture.rs`).
- Through the host (harness-host `tests/skills.rs`), and the canary skill:
  with it loaded every verdict of the fixture set is unchanged, and the
  same over generated skills (`tests/skills_canary.rs`).

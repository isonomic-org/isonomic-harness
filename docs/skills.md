# Isonomic Skills

A skill is a folder that teaches an agent one kind of task, in the open
skill format (R16) without changes: a `SKILL.md` with a short header and
instructions, and optional `scripts/`, `references/` and `assets/`. The
loader, the catalog and the tools are the crate `harness-skills`, which has
no I/O. The store (the three roots, hashes, review) is the engine's.
The choices made here are in `docs/kits-deviations-skills.md`.

**A skill is data, never authority.** Nothing a skill carries changes a
verdict, a grant, a budget, a preset or an offered tool. `allowed-tools` is
read as text and used for nothing. The tools that read skills have no
effect and no scope, and skill text reaches the model through the catalog,
tool results or an explicit selection on a message. The one tool that
writes, `skill_save`, always asks the person and saves a skill that is off.

One thing follows from where a skill comes from, never from what it says.
A personal skill was written or imported from outside Isonomic. A
skill attached to a message or a tool result carrying personal skill text
sets the session's untrusted flag. This includes a refusal that quotes
the skill or a `skill_search` result that returns its summary. The loop
reads the root from the skill block or the result's `meta` (`root`, or
`roots` for a search), live and from the log. This can only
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
3. the order is: skills the preset names, in its order; pinned skills;
   then by name (byte order). When a skill was last used does not move
   it, so the section, and the system text that holds it, is the same
   each time the session loads;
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

## Attaching skills to a message

Use `Host::send_with(caller, session, input, SendOptions::skills(names))`
for a deliberate selection. The host keeps the first occurrence of each
name, in order. It rejects more than two distinct names. Typing a skill
name in a message has no effect. The host alone constructs skill blocks.

A selection can include a skill outside the catalog preview. The host
checks the enabled skills for the owning app, their format, the preset's
`[skills] use` and the kits currently offered. One unavailable selection
rejects the entire message. No tool or permission changes as a result.

The message stores part one of each selected skill after the person's
own blocks, with its name, root, hash, part and total. The host uses the
same paging as `skill_view`, with an 8 KiB default when the session has
no result cap. If more parts exist but the session cannot load them, the
first page explains why. The full message must still fit `MESSAGE_MAX`.

Each stored selection counts as a load. A repeated `skill_view` at the
same hash sees the usual repeat notice, including after restart. A new
explicit selection always includes the full first page. Personal skill
content counts as untrusted. Only the person's own text contributes
searchable words or evidence for saving a memory.

## Saving a skill

`skill_save` lets the agent write down what it learned. A skill is
instructions a model will later follow, so a save is held to more than any
other change:

| Tool | Input | Result | Effects | Offered |
| --- | --- | --- | --- | --- |
| `skill_save` | `name`, `description`, `text` | "Proposed": the skill is stored as a personal skill that is off | `modifies_data`, scope `skills` | When the preset has `[skills] save = true` and the app may save skills |

- **It always asks.** No grant covers the scope `skills` (id `personal`,
  label "Your skills"): the host answers "ask" for it without consulting
  the grants, at every autonomy level, and the access says the change
  cannot be undone. Under `strict` the rule is `autonomy`, otherwise
  `grant`.
- **The approval shows everything**: the name, the description and the
  whole text as preview items, never cut, whatever the result cap is.
- **Only "once" is offered**, and an answer for longer is held to once:
  nothing is remembered, and the next save asks again.
- **The saved skill is off.** `SkillStore::propose` keeps it as a personal
  skill that is not approved. It is in no catalog, no search and no load,
  in this session or any other, until the person reads and approves it in
  their skills list. That approval is separate from the one that saved it.
- **A save only adds.** It never replaces, edits, enables or removes a
  skill. A name any kept skill has is refused with `skills.exists`
  before the person is asked: any root, any state (on, off, or proposed
  and waiting for the person), and any app's own skills, not only the
  saving app's (`SkillStore::taken`), since a personal skill wins over
  the others in every app. The store refuses it again as it writes.

The call is checked before the person is asked, and again as it runs, so a
save that cannot work is a result and never an approval: the name follows
the format's rule and is not a root's name; the description is 1 to 1024
characters, put on one line; the text is not empty and at most 16 KiB
(`save::MAX_TEXT_BYTES`); neither holds a character that does not show
(`save::hidden`): a control character other than a line break or a tab,
a zero-width character, a filler or a blank that draws as nothing, a
variation selector, a tag, a line or paragraph separator, or a direction
mark. Such a character is refused wherever it is, at the ends too, and
is never folded away: in the description only the plain space (U+0020),
the tab and the line break become one space. Inside the line every
other space that takes room (a no-break space, a wide space) stays the
character it is. Spaces of any kind at the ends of the description or
the text are dropped before the person is asked, and a description of
spaces alone is refused. An emoji written with a variation selector is
refused with the rest. Such a call fails with `skills.invalid`. The tool
writes
the `SKILL.md` itself: a header of `name` and `description`, then the
text. So a saved skill names no kits, no tools and no version, and what is
stored reads back as exactly what the person was shown.

The result's `meta` records `skill`, `state` (`proposed`) and `hash`. It
names no root: a save brings no skill's text into the session and sets no
flag. Once approved and loaded, the skill is personal text like any other.

The tool is offered with or without a catalog, to interactive sessions
whose profile and model get a skill budget, by a host that has a skill
store, to an app that may save skills (`ScopeResolver::may_save_skills`,
asked again at every call, which is refused without asking anyone once
the app may not). It cannot be named in `tools.allow`. A fork may save
where its parent may.

## The store and the host

`SkillStore` answers for one app: `enabled`, `skill`, `files`, `read`,
`used`, and `taken` and `propose` for a save. A skill that is off, a personal skill not yet approved and another
app's skills do not exist. `MemorySkills` is the fake; `store::contract`
is the suite both the fake and the engine's store run.

`SkillsKit` (in `Deps.kits`; the deprecated `Deps.skills` stands for
one) is the host's skill store. A host given one
registers the three tools; a new interactive session whose preset has
`[skills] use` gets the catalog and its tools, and one whose preset has
`save = true` gets `skill_save` if its app may save. A fork is offered what its
parent is; a purge forgets.

```toml
[skills]
use = ["bundled"]   # roots (bundled, app, personal) and skill names
save = false        # true offers skill_save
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
- The save: what a call must hold, what the approval shows, what is
  stored and that it reads back as shown, over generated text, every
  kind of character that does not show, and a name a personal skill
  that is off holds (`tests/save.rs`); through the host, that it is
  offered only where the preset allows, asks at every autonomy level
  whatever the grants say, offers once only, is listed nowhere
  afterwards, and that a fork and a session read back by a new host keep
  the tool and still ask (harness-host `tests/skill_save.rs`).
- Through the host (harness-host `tests/skills.rs`), and the canary skill:
  with it loaded every verdict of the fixture set is unchanged, and the
  same over generated skills (`tests/skills_canary.rs`).

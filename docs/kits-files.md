# The files kit

Eight tools over the host's `FileSystem`, held as a `FilesKit` in
`Deps.kits` (`FilesKit::new(fs)`, or `FilesKit::with_reader(fs, reader)`
with a `DocumentReader`). `MemoryFs` is the fake. `files_kit(fs)` and
`FileSystem::search` still compile for one release, deprecated. Paths are
logical: a linked folder's label, then the path inside it. The frame
(offer, verdicts, remembering) is in `kits.md`; differences from the
references are in `kits-deviations.md`.

## Specs

Specified in `harness_core::kits::FILES_SPECS`; scope kind `folder`. `*`
marks a required field. P reads private data, U ingests untrusted
content, M modifies data.

| Tool | Fields | Effects | Runs |
| --- | --- | --- | --- |
| `list_dir` | `path`*, `after`, `depth` (1 to 3) | P | parallel, core |
| `read_file` | `path`*, `from_line` (`-N`: the last N), `lines` | P U | parallel, core |
| `search_files` | `path`* (may end `*.md`), `query`*, `in` (`names`, `text`, `regex`), `after` | P U | parallel, core |
| `write_file` | `path`*, `text`*, `append` | M | serial |
| `edit_file` | `path`*, `find`*, `replace`*, `all` | M P U | serial |
| `move_path` | `from`*, `to`* | M | serial |
| `trash_path` | `path`* | M | serial |
| `undo_change` | `path`* (empty: the latest change) | M | serial, offered last |

Each spec is at most 400 bytes and 4 fields; the three core specs total
1,108 bytes, inside the 2,048 of profile `intel`, which reaches the others
through `find_tool`. Offered: the read tools when the app has a linked
folder with a read grant, or the session has an attachment with text; the
change tools when a linked folder has a write grant.

## Results

In every message `P` is the logical path, clipped to 160 bytes. Sizes are
written with thousands separators.

- **`list_dir`**: `Design:` then one row per entry (`a.md  3 bytes  DATE`,
  a folder ends in `/`, children indented). The root lists `Linked
  folders:`, with `(read only)` marks and `Attachments/` when the session
  has one. A nested folder over 50 entries shows 50 and `(K more)`. Cut:
  `37 more. Call again with after = icons/b.svg to go on.`
- **`read_file`**: `P, lines 1 to 40 of 212. Go on with from_line = 41.`
  then the lines. A line over 512 bytes is several display lines, and
  every line number counts display lines. A file up to 64 MiB is read as a
  window in one pass. Notes in the header: `(UTF-16)`, `(PDF, 12 pages, as
  text)`, `(notebook, 2 cells, as text)`. Empty, past the end and the tail
  each have their sentence.
- **`search_files`**: names give one path per line, by the forgiving name
  match or, for a wildcard, newest first. Text and pattern hits are
  `P:LINE: TEXT`, at most 200 bytes around the match. With three hits or
  fewer and no `after`, two lines of context come with each (`P-LINE- TEXT`,
  groups split by `--`). Closing lines: `12 more. Call again with after =
  Design/a.rs:88 to go on.`, `More than 250 matches. ...`, `Stopped after
  10 s (N entries); results are partial. Narrow the folder.` and
  `Skipped: 3 not text, 1 too large, 1 secret-like.`
- **`write_file`**: `Created P (120 bytes).`, `Replaced P (120 bytes, was
  96).`, `Appended 40 bytes to P (now 160 bytes).` Replacing a file needs
  a whole read of it by this session first (`files.not_read`).
- **`edit_file`**: `Edited P, matched by the exact text. Lines 12 to 14 now
  read:` then the lines. The match ladder tries the exact text, then whole
  lines ignoring trailing spaces, then spaces at both ends, then
  typographic punctuation folded; each step must find one place unless
  `all` is set (`Edited P: 5 places replaced, the first on line 12.`). A
  match by a loose step is re-indented to the file (` Indentation was
  adjusted to the file.`). On a miss the closest lines are shown.
- **`move_path`**, **`trash_path`**: `Moved to P.`, `Moved P to the Trash.`
- **`undo_change`**: `Undid the edit of P; it is as it was before.`

A change whose JSON file stops parsing adds `Warning: P is not valid JSON
at line 1, column 9.` A change whose text holds a line that stands for
left-out content (`// ... rest of code`) is refused (`files.placeholder`).

### Versions and the guard

Every read and change gives the file's `version`. The kit keeps, per
session, what each file was when the session last saw it. A change to a
file that is no longer in that state is `files.stale` (`P changed since it
was read. Read it again.`); the service checks again at the write
(`FileSystem::write_if`). Moves, trashes and undos update what the session
saw.

### Meta

For the person's view, never the model: `scope`, `backend` (`host`),
`path`, `to` for a move, `pre_image` (the call id) for a change that can
be undone, `version`; for reads `first`, `last`, `total` and `as`
(`document`, `notebook`); for changes `added`, `removed`, `diff` (hunks
`{old_start, old_lines, new_start, new_lines, text}`, absent when large),
`created`, `step`, `places`, `warning` (`json`); for `undo_change`,
`undid`.

## Codes

All in `harness_core::kits::files_errors`.

| Code | When |
| --- | --- |
| `files.not_linked` | The path starts with no linked folder's label. |
| `files.read_only` | A change in a folder linked for reading, or in `Attachments`. |
| `files.outside_folder` | `..`, an absolute path, or a link that leads out. |
| `files.protected` | Version-control metadata; for a change also the instruction files and names the session protects. |
| `files.not_found` | Nothing there; close names follow. |
| `files.exists` | Something is at `to`; a folder moved into itself. |
| `files.not_text` | Binary by kind or content; a special file; a container document written. |
| `files.too_large` | Over 64 MiB to read, 4 MiB to change, 50 MiB for a document. |
| `files.no_match`, `files.many_matches` | `edit_file` found no place, or more than one. |
| `files.cross_folder` | A move between two linked folders. |
| `files.changed` | The file no longer holds what the caller read (service). |
| `files.stale` | Not in the state this session saw; changed twice under one edit; appeared during a create. |
| `files.not_read` | A whole replace of a file this session has not read in full. |
| `files.bad_pattern` | A wildcard or pattern that does not compile or is over 1,000 bytes. |
| `files.placeholder` | A line of the new text stands for left-out content. |
| `files.is_folder` | A folder where a file is needed. |
| `files.no_reader`, `files.encrypted` | No document reader for this kind; the document needs a password. |
| `files.unsupported` | A notebook given to a change tool. |
| `files.changed_since`, `files.undo_conflict`, `files.nothing_to_undo`, `files.not_undoable` | The undo refusals (below). |
| `files.not_kept` | Host error of `undo_change`: nothing was kept, or the change is already undone (by the person or by the model). |

## Wildcards

Matched without letter case. `*` any run but `/`; `**` any run with `/`
(`**/` also matches no folder); `?` one character but `/`; `[abc]`,
`[a-z]`, `[!a]`, `[^a]`; `{a,b}` one of the alternatives, not nested; `\`
makes the next character literal. Without `/` a wildcard matches base
names at any depth; with `/`, the path inside the searched folder.

## Patterns

`in = regex` takes this subset, which every `FileSystem` must accept and
all that `MemoryFs` accepts (`files::pattern`, no outside code). A match
is tested one line at a time, without the ending.

- Literals; `.`; `\d \D \w \W \s \S \t \b`; `\` before a special
  character; classes `[abc]`, `[a-z]`, `[^a-z]` (with `\d \w \s \t`).
- Groups `(x)` and `(?:x)` (nothing captured); alternation.
- `* + ?`, `{n}`, `{n,}`, `{n,m}` with `m <= 100`, and their lazy forms.
- `^` and `$` at the line's start and end; `(?i)` at the very start.

Refused with `files.bad_pattern` and `not supported`: back-references,
look-around, named groups, other flags, `\p{..}`, `\x..`, `\u....`, `\A`,
`\z`, `\B`, POSIX classes, possessive repeats. Other reasons carry the
1-based character: `The pattern does not compile: unclosed group at
character 1.`

## Secret-like files

`.env` and `.env.*` (but not `.example`, `.sample`, `.template`), names
ending `.pem`, `.key`, `.p12`, `.pfx`, `.kdbx`, the usual private key
names, `.netrc`, `.npmrc`, `.pypirc`, `.htpasswd`, and `credentials` in a
`.aws` folder; never a `.pub`. Reading, writing or editing one, moving
one away or onto such a name, or moving one to the Trash, asks with
rule `sensitive` and `remember` `once` at every autonomy level, even under
a standing grant; it adds an ask and loosens nothing. Content searches skip
them and count them.

## Documents and notebooks

`read_file` on a PDF, text document, sheet or slides asks the kit's
`DocumentReader` (`kinds()`, `extract(at, version) -> DocText`) and pages
the text as if it were the file. The text a reader gives: a PDF page
starts `== Page N ==`; a sheet `== Sheet NAME ==`, then tab-separated
rows, at most 5,000 rows and 256 columns, then `(K more rows)`; a slide
`== Slide N ==`; a text document one line per paragraph, a heading as `# `
and its text, a table as tab-separated rows. Text over 4 MiB is cut at a
line end. The last page adds `Pages with no text: 4, 5.` and `The text
was cut at 4 MiB.` when they apply. The kit caches 4 documents and 8 MiB
of text, by version. Searches do not look inside documents.

A notebook renders as `== Cell N (code) ==` and its source, then `--
Output --` with stream text, plain results, one line per image output,
and an error's name, value and up to 10 traceback lines; a cell's output
is cut at 2,000 bytes. Notebooks are read only for now.

## Attachments

An attachment whose text is over 2,048 bytes reaches the model as one line
naming `Attachments/NAME`; the logged block is unchanged. The session's
`Attachments` folder holds every attachment with text, and the read tools
serve it with the same paging and messages. It is read only. Its grant is
the session's own (scope `attachments:<session>`); another chat is denied.
Once the session has an attachment, `Attachments/` names this folder even
when a linked folder has that label.
The kit hears new attachments from the host's `send` and rebuilds them
from the log on load.

## The service and undo

- **The service checks again.** A `Place` names the app. Whatever a caller
  puts in one, the service refuses a folder that is not linked for that
  app now, a change in a folder linked for reading only now, a link that
  leads out, and a protected place. Changes are tied to their call and can
  be undone (`FileSystem::undo`), where the service says so for each
  place the change touches (`reversible_at`, the folder's answer by
  default), asked once at access and handed to the change itself
  (`write_with`, `rename_with`, `trash_with`: kept or not, as that
  call's approval said); an undo waits, with
  `files.changed_since`, for a later change on the same places to be
  undone first, and refuses, with `files.undo_conflict`, while a place
  it would put back holds anything but what the change left there
  (changed outside the engine since), or a folder above one is no longer
  a folder. Once the person confirms, `undo_with(.., overwrite: true)`
  puts the places back over such a change (what is there now goes to the
  Trash, never away; a removed folder above what comes back is made
  again) and notes that it overwrote, with what it moved. It checks
  every place first and changes nothing if one fails; every other
  refusal stays, a folder above that is now a file included. A purge drops what was kept for the
  undo of the purged sessions' changes (`FileSystem::forget`): a kept
  file's content is the person's data. `files::contract` is the suite;
  the engine's service runs it too.
- **`undo_change`** lets the person undo a change by asking in the chat.
  Its one field, `path`, names a changed file or folder; empty means the
  latest change. `access` picks the change once, from
  `FileSystem::changes` (this session's changes that are not undone,
  newest first; the tool asks for 32): the latest at, under or above
  `path`, or the latest of all. The call undoes exactly that change
  (`FileSystem::undo`), after checking it is still undoable (another
  undo may have taken it since; then it says so, and undoes nothing).
  Only this session's changes are found, never another session's or
  app's, so a fork does not find its parent's. The approval names the change's folder, shows
  "Undo" (like "Edit of Design/notes.md", "Move of A to B", "Move of A
  to the Trash") and "Restores" for each path ("as it was before", or
  "removed (it did not exist)"), and is not reversible (there is no
  redo): it asks even under a standing allow, and only once. Refused at
  access, without asking: `files.nothing_to_undo` (no such change; the
  message names up to ten paths this chat can undo), `files.changed_since`
  (a later change, by any session, touched its places),
  `files.not_undoable` (made with nothing kept), `files.undo_conflict`
  (its places were changed outside the engine since, or a folder above
  one is no longer a folder), and the read-only,
  not-linked and protected checks of the folder as it is linked now. The
  result reads like "Undid the edit of Design/notes.md; it is as it was
  before." Offered with the other changes, last: on the smallest tool
  budget it is the first to go.

## For the person

- `Host::undo_change(caller, session, call, token, overwrite)` undoes one
  change with the person's Undo token (`Target::Undo`, two minutes).
  `overwrite` puts the change back over newer content, which goes to the
  Trash. Returns `UndoReport { restored, trashed }`.
- `Host::session_changes(caller, session, turn)` lists the files a turn
  or the session changed: `ChangedFile { path, state, calls, added,
  removed, undoable, by }`.
- `FilesKit::protect(session, names)` adds base names the session's
  change tools refuse.

## Suites

- `files::contract::run` and `run_reads`: the first suite, unchanged.
- `files::contract::v2::run_v2(make)`: 28 rows over guarded reads, windows,
  searches that go on, guarded writes and undos. A backend implements
  `BenchV2`; a method that answers `false` or `None` says the backend
  cannot arrange that case, and its rows are reported skipped, never
  passed. `Report::assert_complete(may_skip)` names the rows a backend may
  skip; the canary row is never skipped. `MemoryFs` runs all 28.
- `files::docs::contract::run_reader(reader, bench)`: 9 rows over a
  `DocumentReader`. A `ReaderBench` without a sample returns `None` and
  the row is skipped. The fake reader runs all 9.

## Schema

Revision 6 adds the rule `sensitive` to `approval.request.rule`. The new
codes are open strings; the new meta fields and spec fields are additive
and raise no revision. `Access.sensitive` is not serialised.

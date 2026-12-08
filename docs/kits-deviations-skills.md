# Tool kits: deviations, skills (harness #51)

The skills part of `docs/kits-deviations.md`, under the same rules: every
place the code differs from its reference, and why. References are named
by ID only. The numbering runs on from that file.

References opened at their pins: R16 (Behaviour) the specification and
`skills-ref` (`parser.py`, `validator.py`, `models.py`, `prompt.py`, tests);
R1 (Port) `skills/src` (parser, model, selection, tests) and
`ext/skills/src` (`catalog.rs`, `catalog_prompt.rs`,
`selection.rs`, `render.rs`, `invocation.rs`, `loader/host_merge.rs`,
tests); R14 (Behaviour) `tools/skills_tool.py`. Code is taken from R1 only:
the budget allocation, the cut with `...`, the one-line rule, the header
split and the merge by name.

26. **The header reader is written here**, for the part of YAML the format
    uses (`docs/skills.md`). R1 and R16 use YAML libraries; the design
    names none and the no-I/O allow-list has none. Typed scalars are text
    (`1.0`, `true`, `null`). For the owner to confirm.
27. **A name holds only `a` to `z`, `0` to `9` and hyphens**, with the
    length and hyphen rules, as R16's specification text says. R16's
    validator is wider: it folds compatibility forms (NFKC) and then takes
    letters and digits of any script. Folding needs tables, which need a
    dependency the design does not name; without folding, the wider rule
    makes two valid names that read the same. So the narrow reading is the
    one that fails closed. Refused here and valid in R16's validator:
    names in other scripts, accented letters (composed or with a combining
    mark), full-width and mathematical letters, ligatures, superscript
    digits, and a letter that draws as nothing (U+3164). Refused in both:
    uppercase, joiners, the soft hyphen, direction marks. Widening later,
    with folding, breaks no skill; narrowing would. For the owner.
28. **Four of R16's validator cases are left out, not inverted**:
    `test_i18n_chinese_name`, `test_i18n_russian_name_with_hyphens`,
    `test_i18n_russian_lowercase_valid` and `test_nfkc_normalization`.
    Each expects a name entry 27 refuses. `tests/format.rs` shows those
    names and the look-alike forms refused;
    `test_i18n_russian_uppercase_rejected` is ported as written.
29. **Where R1 and R16 disagree, R16 wins.** R1 skips unknown fields,
    makes up a missing name and tidies a bad one; here those are problems.
    Kept from R1: a plain value holding `: ` is text, the cut of a
    trailing comment, and the header ends at the next `---` line (R16
    splits on the text `---`). See entry 42 for an indented `---`.
30. **An empty `compatibility` is a problem.** The specification says 1 to
    500; R16's validator checks only the upper bound.
31. **R1's discovery is not ported**: scanning folders, plugins,
    namespaces, aliases, locators, remote sources. The crate has no I/O;
    the store finds skills.
32. **Selection is the design's, not R1's.** R1 selects skills a message
    mentions; the design has no mentions. R1's rules kept for names:
    enabled only, one skill per name, a stable order. R1 leaves out a name
    two skills share; the design gives it to the higher root.
33. **The budget is bytes and covers the whole section**, intro and
    closing line included. R1 counts tokens or characters and charges the
    lines. With no room for one name there is no catalog; R1 can show the
    omission line alone. A line is `- name: summary`, without R1's path.
34. **A shadowed skill is not offered from the lower root.** A personal
    skill hides a bundled one of its name even where the preset uses only
    `bundled`. The design does not say; the person's override stands.
35. **`skill_view` shows `references/` and `assets/` only.** R14 shows any
    file of the skill; the design says scripts are run, not read. A load
    is checked again as it runs (still enabled, valid, kits offered).
36. **`skill_search` matching is ours**: whole words, a prefix of three
    letters or more, name over summary over description, and nothing
    under half the best score. No reference specifies it.
37. **The `SkillStore` methods are ours**; the design names the trait
    only. The contract suite is beside the trait in harness-skills (as
    entries 7 and 15), not in harness-testkit.
38. **Properties are seeded loops, and the reader's fuzz is a seeded
    test** (as entries 6 and 14): the repository has no coverage-guided
    fuzz setup. For the owner: whether to add one. "No skill text changes
    any verdict" runs generated headers and bodies through the canary's
    comparison (harness-host `tests/skills_canary.rs`).
39. **The catalog is rebuilt when a restarted host loads a session.** The
    recorded prompt stands; a later change of tools re-records it with
    the rebuilt catalog. The design says fixed for a session.
40. **The canary's "control removed" run honours the header through the
    preset**, since a test cannot remove host code.
41. **`bundled`, `app` and `personal` are not skill names.** The design
    says `use` takes the three roots or skill names and does not say
    which wins. A skill with a root's name is refused by the loader, and
    an entry that is a root's name is read as the root only, so
    `use = ["bundled"]` offers bundled skills and nothing else.
42. **An indented `---` neither opens nor ends a header.** R1 trims the
    line, so a `---` inside a block of text ends its header early. Here
    the line may have white space after it, not before.
43. **Skills are for interactive sessions only**, as kits are (harness-host
    `kits.rs`). The design does not say; the host
    refuses the other classes in this milestone. A preset of another
    class with `[skills] use` or `save = true` is accepted and offers
    nothing.
44. **A result cap under 1024 bytes refuses the skill tools**
    (`skills.unavailable`, cut to the cap): a part's first line and a
    useful piece of text do not fit under it. No profile has such a cap.
    A file name over 256 bytes is refused, which bounds `meta.file`.

## Saving a skill

Choices `skill_save` makes where nothing else decides them
(`docs/skills.md`, "Saving a skill").

45. **`skill_save` only creates.** It takes `name`, `description` and
    `text` and writes the header itself, so a saved skill carries no
    metadata, kits or `allowed-tools`. There is no tool to edit, replace
    or remove a skill, or to write its files.
46. **The name rule is the format's** (entry 27), and a root's name is
    refused (entry 41).
47. **A save shadows nothing.** A name that any skill enabled for the app
    has is refused, bundled and app skills included: personal wins over
    both, so a saved skill of that name would replace reviewed
    instructions once approved. A personal skill that is off, or
    proposed and waiting, a bundled skill that is off, and another app's
    own skill are known only to the store, so the tool asks it
    (`SkillStore::taken`, ours as entry 52; every root, state and app)
    before the person is asked: no approval is spent on a name the store
    would refuse. The answer tells the model that the name is taken and
    nothing else; that a name is taken in another app is the one thing a
    session learns of that app's skills, on purpose.
48. **The text is at most 16 KiB**, since the person reads all of it
    before answering, and a character that does not show is refused in
    the text and the description: every character a renderer may leave
    out, the blanks and fillers that draw as nothing, and the
    separators. Variation selectors are among them, so an emoji that
    needs one is refused too; plain text is enough for instructions.
    Open: the limit's value.
49. **No scan in the harness.** The person reads the whole text twice
    (the approval, then the skills list); a scanner is the store's.
50. **Grants are not consulted for the scope `skills`.** Nothing covers
    it: the host answers "ask" itself and remembers nothing, whatever a
    grants service holds.
51. **`skill_save` needs no catalog.** It is offered when the preset
    allows it and the profile has a skill budget, also with `use` empty.
52. **`SkillStore::propose` and `taken` are ours** (as entry 37), and a save's result
    names no root, so it does not count as personal text.

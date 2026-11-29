# Third-party notices

Code in this repository that is ported from other projects, with each
project's licence notice. Repository text elsewhere names these projects by
reference ID only.

## R1: openai/codex (codex-rs), commit df06542

Ported into:

- `crates/harness-toolkit/src/files/ladder.rs`: the line steps of the match
  ladder and the punctuation table, from
  `codex-rs/apply-patch/src/seek_sequence.rs`.
- `crates/harness-toolkit/src/files/lines.rs`: the line-ending model, from
  `codex-rs/apply-patch/src/text_file.rs`.
- `crates/harness-toolkit/tests/parity/R1/`: test cases from
  `seek_sequence.rs` and `codex-rs/apply-patch/src/file_update_tests.rs`.
- `crates/harness-skills/src/catalog.rs`: how a tight budget is shared
  between catalog lines, the cut of a long description and the one-line
  rule, from `codex-rs/ext/skills/src/render.rs` and
  `codex-rs/skills/src/parser.rs`; the merge of skills by name, from
  `codex-rs/ext/skills/src/loader/host_merge.rs`.
- `crates/harness-skills/src/header.rs`: the split of a header from its
  file, from `codex-rs/skills/src/parser.rs`.
- `crates/harness-skills/src/reader.rs`: the rule that a plain value
  holding `: ` is text, and the cut of a trailing comment, from
  `codex-rs/skills/src/parser.rs`.
- `crates/harness-skills/tests/parity/R1/`: test cases from
  `codex-rs/skills/src/parser_tests.rs`, `selection_tests.rs`,
  `codex-rs/ext/skills/src/render_tests.rs` and
  `loader/host_merge_tests.rs`.

Its NOTICE file reads, in the part that applies:

    OpenAI Codex
    Copyright 2025 OpenAI

Licensed under the Apache License, Version 2.0.

You may obtain a copy of the License at
http://www.apache.org/licenses/LICENSE-2.0. Unless required by applicable
law or agreed to in writing, software distributed under the License is
distributed on an "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY
KIND, either express or implied. See the License for the specific language
governing permissions and limitations under the License.

The ported code was translated and changed: each ladder step must match
exactly one place, lines borrow from the file instead of owning their text,
and a replacement adds no ending to a file's last line.

## R2: aaif-goose/goose, commit d1438fd

Ported into:

- `crates/harness-toolkit/tests/parity/R2/`: test cases from
  `crates/goose/src/agents/platform_extensions/developer/edit.rs`. No other
  code is taken.

Its LICENSE file carries this notice:

    Copyright 2024 Block, Inc.

Licensed under the Apache License, Version 2.0, on the terms given above
for R1.

## R16: agentskills/agentskills, commit 83021e2

Ported into:

- `crates/harness-skills/tests/parity/R16/`: test cases from
  `skills-ref/tests/test_validator.py` and `test_parser.py`. No other code
  is taken; the format is followed from its specification.

Its LICENSE file carries this notice:

    Copyright 2025 Anthropic, PBC

Licensed under the Apache License, Version 2.0, on the terms given above
for R1.

Its documentation is licensed separately, under the Creative Commons
Attribution 4.0 International licence (CC-BY-4.0,
https://creativecommons.org/licenses/by/4.0/), per its README.
`crates/harness-skills/tests/format.rs` carries short examples from the
specification in that documentation ("Agent Skills specification",
agentskills/agentskills, `docs/`, at the commit above): the example
headers and the example values of `name`, `description`, `license`,
`compatibility`, `metadata` and `allowed-tools`. They are changed: names
of outside products and tools in the examples are replaced with neutral
text, and each is set inside a test. Whether these examples may sit in a
file under this repository's licence is a point for the attorney review.

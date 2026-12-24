# Contributing to isonomic-harness

See `README.md` for the layout and the commands to run before pushing, and
`docs/spec.md` for what the harness does.

- Branch from main and open a pull request with one topic. Required checks: "rust / fmt, clippy, test (ubuntu-latest)" and "rust / file sizes and names".
- A change to the session event schema (`harness-core`) needs a maintainer's approval.
- Every source and doc file stays under 20 KB.
- Never commit secrets, keys or tokens. Report a security problem as `SECURITY.md` describes.
- This repository is licensed GPL-3.0-or-later. Keep `LICENSE` unmodified, keep `license = "GPL-3.0-or-later"` in every `Cargo.toml`, and start every new source file with `Copyright 2026 Anud Inc.` and `SPDX-License-Identifier: GPL-3.0-or-later`. Keep existing copyright and licence notices.

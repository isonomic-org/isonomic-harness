# Files kit deviations, second round

Entries 1 to 25 are in `docs/kits-deviations.md`, 26 to 52 in
`docs/kits-deviations-skills.md`. The numbering runs on. These are
differences between the build and its plan for the second files round.

53. **Existing tests changed where a new rule reaches them.** The plan
    kept them unchanged, but the read guard (a whole replace needs a whole
    read), context rows on short searches, re-indent on loose matches,
    window reads, the 250-match limit, the search cursor, `files.is_folder`
    and the not-read check change what they see. Each was given the read
    or the expectation the rule now asks for; none was dropped.
54. **Three more fixtures changed.** `kits-files-read` changes texts the
    plan kept (context rows, `Skipped: 1 not text.`, the binary message);
    `tools-find` and `tools-coerce` record the files specs and change with
    them. Each is in `fixtures/CHANGES.json`.
55. **The first suite's file gains two lines.** `files/contract.rs` holds
    `#![allow(deprecated)]` and `pub mod v2`; its rows are unchanged.
56. **The log view keeps `session.start`.** A summary or title request
    built from the view lost the outside-content framing without it, and
    the request could not be rebuilt from the log. `harness-log` now keeps
    the event in the view's log.
57. **The person's Undo token is `Target::Undo { call }`**, the host's
    token type (as `Target::ProcessInput`), not a policy action kind.
58. **Attachments are a per-session memory folder.** Their versions read
    `m1`, not `a:<blob>`, and their dates are the start of the epoch. The
    host hands new attachments to the kit in `send`, before the offer is
    refreshed, so the attachments of a refused message stay readable until
    the session is loaded again. A new attachment raises the kit's
    revision, so the read tools are offered at once.
59. **Messages give sizes with thousands separators**
    (`Design/huge.log is 67,108,865 bytes; ...`). A cut piece gets no
    added line end.
60. **The context separator `--` also stands between files.**
61. **Two linked folders with one label answer `files.not_linked`**, as
    the other unknown-label cases.
62. **The JSON warning uses the JSON reader the crate already has**
    rather than a hand-written checker.
63. **Some rule tests take another route.** The restart test of the guard
    uses a live log and a restarted host, not the fixture; the grant test
    of the offer opens a new session after the grant; the pattern search
    test compares hit rows only, since short searches now carry context;
    the eight states of the sensitive rule are private and untrusted
    flags at the supervised and trusted levels.
64. **Kit additions beyond the plan.** `FilesKit::undone(session, meta)`
    drops what a session saw of the places an undo restored, and
    `Kit::revision` of the files kit moves when attachments arrive.

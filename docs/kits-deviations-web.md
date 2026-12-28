# Web and browser kit deviations, second round

Entries 1 to 25 are in `docs/kits-deviations.md`, 26 to 52 in
`docs/kits-deviations-skills.md`, 53 to 64 in
`docs/kits-deviations-files.md`. The numbering runs on. These are
differences between the build and its plan for the second web and
browser round (`kits-web.md`, `kits-browser.md`).

65. **One `Ran` for every suite.** The egress, search and surface suites
    return the same `Ran` from the shared suite module, each with its
    canary first; the old surface cases stay as counted rows of
    `SURFACE_ROWS`, and old cases whose rule changed were given the new
    rule.
66. **The three press tokens are host targets.** `Target::BrowserTakeOver`,
    `BrowserShow` and `WebDeny` sit with the host's other token targets,
    as `Target::Undo` does; their lifetimes (10 s, 10 s, 120 s) are in
    harness-policy beside the other token constants.
67. **No `WebKits` struct.** The host finds each kit in `Deps.kits` by its
    type; `open_kits`, `web_logged` and the activity sender are methods of
    the host's state in `web.rs`, and the browser calls are in
    `browser_control.rs`.
68. **`set_web_deny` takes a session.** A press's token is minted in a
    session, so the call names the one the person was in. The list still
    applies to every session, the browser's included
    (`BrowserKit::resite`, which the plan did not list).
69. **The save card's limit reads `50 MiB`**, the unit the limit is
    counted in.
70. **A port is an `Option<u16>`** in the parsed address, absent for 443.
72. **The fake's subsets.** `ScriptedSurface` does not cut frames at 8
    frames, 200 lines or 8 levels and has no leave-page dialog; an engine
    covers those rules.
73. **More than two matching options** are named as `N options contain`;
    two keep the plan's `Two options contain`.
74. **One console error** reads `1 new console error. Read it with
    show=console.`
75. **Page views keep 300 bytes for their lead line** in every budget,
    where the plan kept 64 for the part line, so the parts of an action's
    result and of a later `page_read` are the same parts.
76. **An action with events reports `The page changed.`** before the
    event sentences even when the text is the same.
77. **The surface bench grows.** `Bench` serves a `Doc`, drives the
    scripted clock (`now`, `advance`, `hold_clock`) and reports
    connections, dialog answers and files written, so a real backend runs
    the same rows.
78. **Older page views live in harness-log.** `older_page_views` and
    `PAGE_HEAD_BYTES` are defined in `harness_log::pages` and re-exported
    by harness-compact, so the history view plans the same trims as the
    event plan. `TrimCandidate` gains `head_bytes` and `tail_bytes` (the
    cut it is weighed at), and `HistoryView::page_views` lists the views.
    A view no longer than its head and the trim's note is not trimmed:
    trimming it would make the request longer.
79. **Helper sessions.** The host still creates no delegated session, so
    T-WEB-38-1 builds the browser kit's tool list for the delegated
    class, which is what such a session would be offered.
80. **Host tests run the host, not the fixture.** T-WEB-08-3 reloads a
    live session and T-WEB-25-2 rebuilds the requests of a live session
    with activity lines sent; `cargo xtask replay` rebuilds the requests
    of `web-chosen` and `browser-control`. The `browser-control` fixture
    starts with no session allow (the three-flag ask needs none) and
    carries the judged effects on its approval card; `tool.call` keeps a
    tool's declared effects, as the loop writes it.
81. **T-WEB-23-3's notice** is checked as the three-flag rule on the card,
    which is what the window's notice is chosen by; the event holds no
    notice text.
82. **The schema revisions moved.** `docs/schema.md` was at the size
    limit; revisions 2 to 8 are in `docs/schema-revisions.md`, and the
    host's web and browser calls in `docs/host-api-web.md`.
83. **Entry 71 is withdrawn.** `page_open` checks the web kit's private
    values: the host gives the browser kit the web kit's `PrivateStore`
    (`WebKit::private_store`, `BrowserKit::share_private`).
84. **What a page call's access added is not logged**, so on load every
    `page_open`, `page_read` and `page_act` result after the person
    signed in to a site teaches its values. While a session runs, only
    calls whose access added the effect do.
85. **`Egress::save` takes who chose the address** (`save(at, chosen,
    sites, to)`), so it obeys crawler rules as `read_url` does (rule 8.5).
86. **Site patterns with other letters.** `ascii_site` in
    `harness_core::kits::sites` gives a pattern's `xn--` form, with an
    in-house punycode encoder; only letters whose form is certain are
    taken. The host refuses to start with a bad pattern in
    `WebDeps.deny`.
87. **The kept pages** are not keyed by follow mode: an approved call
    takes no redirected kept page, and the site lists changing empties
    them.

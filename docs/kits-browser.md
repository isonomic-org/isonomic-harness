# Tool kits: browser

What the browser kit adds to the frame in `kits.md`. The grant, the site
lists, the address rules and the secret check are the web kit's
(`kits-web.md`). Pieces: `Surface`, `ScriptedSurface` and its `Doc`
pages, `BrowserKit`, `browser::decode`, `text`, `diff`, `report`,
`signed` and the surface suite `browser::contract`, all in
harness-toolkit `browser`; `Host::browser_*` in harness-host.

## Tools

| Tool | Input | Result | Effects | Runs |
| --- | --- | --- | --- | --- |
| `page_open` | `url`, `page?` | The page: id, title, address, its text | untrusted content, outward | serial |
| `page_read` | `page`, `show?`, `find?`, `part?` | The page as it is now, as a view | untrusted content | serial |
| `page_act` | `page`, `action`, `ref?`, `text?` | What changed, then the open pages | outward, untrusted content | serial |
| `page_close` | `page` | `Closed p1.` | none | serial |

Every result ends with the open pages line,
`Open pages: p1 Shop (shop.example, signed in); p2 Pay (pay.example).`,
three by name at most, so there are no tab tools. A helper session is
offered the first two and `page_close`, never `page_act`
(`BrowserKit::tools_for`).

## Sessions and pages

- A private profile per session, empty at its first page, destroyed by
  `forget`: none of the person's cookies, sign-ins or history.
- At most three pages, `p1`, `p2`, … never reused; a fourth is
  `browser.too_many`, naming the three; `page` reuses one. A page opened
  by a page takes a free id or is closed, and the result says which.
- A page no call named for 30 minutes is closed; a call on it says so.
- Only web addresses open: another scheme is `tool.input`,
  `Only web addresses (https) can be opened.` Every request of a page and
  its frames goes through the web kit's address rules and site lists; a
  refused sub-resource does not load and the head counts it; a page's own
  navigation to a refused address does not happen.

## Page text

A backend hands over nodes (`browser::decode`: at most 1 MiB, 20,000
nodes, 64 deep, roles of lower-case letters) and `browser::text::render`
writes every line, so all backends write the same text.

- One line a node, two spaces an indent level: `- role "name"`,
  `- text: words`, `- heading "Shop" [level=1]`.
- Names clipped to 120 bytes and values to 100, with `…`; a value as
  ` = "value"`; a secret field as ` [secret]` with no value ever; five
  options then `| and N more`; states in a fixed order; `[ref=eN]` last.
- Frames: `- frame "name" (site)` for another site's frame,
  `- frame (site) not shown` for one that is hidden or over the limits,
  `- frame (blocked site)` for a refused one.
- At most 800 lines, then `... N more lines. Use find or show=controls.`
- Refs belong to the page's latest state: the surface counts a state
  number a page, raised by every navigation and change of the element
  list. A ref from an older state is `browser.stale_ref`,
  `The page changed. Read it again with page_read.`

## `page_read` views

`show` is `page` (the default), `controls` (headings and lines with a
ref), `text` (the readable text of the live document, by the web kit's
rules) or `console`. Any other word is `tool.input`: there is no
`cookies`, `picture` or `requests` view. `find` keeps the lines of the
body that hold the words, case ignored; `part` pages the body under the
cap with the frame (head lines, part line, body, open pages) reserved.

The head lines: `Page p1: Title`, the address (credentials hidden),
` (still loading)` when the page had not settled, a held dialog
(`Dialog (confirm): "Delete this item?"`), blocked requests, and
`2 new console errors. Read them with show=console.`

The console view is a summary (`Console of p1: 3 errors, 1 warning, 12
others.`), then one line a message, the last 50 since the last
navigation, each clipped to 300 bytes.

## `page_act`

Actions: `click`, `type`, `select`, `submit`, `press`, `hover`,
`scroll`, `back`, `wait`, `accept`, `dismiss` (`Action::ALL`). Anything
else, `evaluate` included, is `tool.input` with the list.

- `ref` for the element actions; `type` replaces the field's whole text
  (empty clears it) and presses nothing; `select` takes the option whose
  label equals `text`, else the one that contains it, and refuses two
  (`Two options contain "Can": Canada, Cancel. Give the whole label.`);
  `press` takes one of fourteen key names; `scroll` `up` or `down`.
- Refused before anyone is asked: an unknown page, a stale ref, an
  element that cannot take the action (`link "Docs" cannot be typed
  into.`), a disabled one, typing into a secret field
  (`browser.secret_field`), a held dialog (`browser.dialog_open`), a
  browser the person holds (`browser.person_control`).
- **The scope is the site of the frame that holds the element.** A
  session approval for the outer site does not cover a foreign frame; its
  card shows `pay.example (inside shop.example)`. The card shows the site,
  the action, the element and any text, whole; for a dialog its kind and
  text and the answer.
- **Asking.** At every autonomy level until the person allows the site for
  the session; "this session" is the longest answer, never "always".
  Another site asks again. A strict session asks for every call.
- **Settling** (the surface's): no fixed sleep; the page is taken when the
  document is parsed, the element list has been still for 80 ms and no
  fresh request runs, at the latest after 800 ms (3 s after a load); a
  navigation has 30 s. `wait` waits for words to appear (or `gone:`
  words to go), up to 30 s, or for the page to settle, up to 10 s; it
  never fails for its condition.
- **The result is what changed.** `Went to U.` and part 1 of the new page
  after a navigation; otherwise `The page changed.` and the new lines of
  the page against the last text the kit sent for it (`+ ` lines, each
  run under its nearest context line, 2,048 bytes and 40 lines at most,
  then `N more new lines. Read the page with page_read.`), or
  `Nothing changed.` Removed lines are not reported. Events follow:
  messages, refused downloads and hand-offs, pages opened, permission
  prompts refused, dialogs dismissed; three at most, then
  `and N more refused requests.`

## Dialogs, downloads, hand-offs

Alerts close at once and are reported. A confirm, a prompt and a
leave-page dialog are held, the oldest first; while one is held only
`accept` and `dismiss` act on the page (`accept` sends `text`, or the
prompt's default). More than eight held, or one held for five minutes,
is dismissed and reported. Permission prompts are refused without a
question. Downloads are cancelled and reported, with
` Use save_url to save it.` when the session has `save_url`; a page's
hand-off to another application and file choosers are refused.

## The person and the browser

- **Takeover.** `Host::browser_take_over` needs a user-action token for
  the page (`Target::BrowserTakeOver`); without one it is
  `MissingUserAction` and writes nothing. It holds the browser and writes
  `browser.person_control {page, on: true}`. While held, every page call
  of the session but `page_close` is `browser.person_control`; a call
  running at that moment loses its result. Nothing the person types or
  sees is returned or kept.
- **Hand back.** `Host::browser_hand_back` releases it and writes
  `{page, on: false, site, signed_in}`; with nothing held it writes
  nothing. Every ref is stale afterwards. The engine calls it with
  `signed_in: None` when the window closes or after five minutes without
  input; then the surface says whether a secret field got input.
- **Signed-in sites.** A site handed back signed in stays so for the
  session (rebuilt from the log on load). A page call on it, its frames
  included, also reads private data (`Access.adds`): the first such
  result sets the private flag, so the next outward call asks under the
  three-flag rule, once only, whatever the session allowed.
- **The window.** `Host::browser_show` shows it (token needed) or hides
  it; `Host::browser_pages` lists the open pages with `signed_in` and
  `held`. Neither writes an event.
- **Activity.** Before a page call runs the host sends a live delta of
  kind `activity`, `Clicking button "Pay" on shop.example`, and after it
  the same with `: done` or `: failed`. Typed text, keys and answers are
  never in it; it is never logged and never in a request.
- **Stop** ends a running page call; the page stays as it is.

## Codes and meta

- **Errors**: `browser.unknown_page`, `browser.stale_ref`,
  `browser.too_many`, `browser.blocked_address`, `browser.secret_field`,
  `browser.failed`, `browser.site_blocked`, `browser.dialog_open`,
  `browser.person_control`, and `tool.input` for input the tool refuses.
- **Meta**: `scope` (`pages`, or the site for an action), `backend`,
  `page`, `address`; `show`, `part`, `parts` for a view; `action`,
  `navigated` for an action.

## Compaction

An older view of a page (a page result followed by a later ok result for
the same `page`) is trimmed first, to its first 160 bytes and no tail,
oldest first, before any other result (`older_page_views`,
`PAGE_HEAD_BYTES` in harness-compact). The log keeps every result whole.

## The suite, the fake and their subsets

`browser::contract::run(make)` returns a `Ran`: the canary
`surface_canary_opens_the_served_page` first, then every row of
`SURFACE_ROWS`. `Ran::assert_complete(all, may_skip)` passes when every
row ran or is named as skipped; a backend names each skip and why. The
`Bench` trait serves `Doc` pages and drives the clock, so a real backend
runs the same rows against a local test server.

`ScriptedSurface` runs every row. Its subsets, which an engine covers:
frames are not cut at 8 frames, 200 lines or 8 levels; leave-page
dialogs, printing and full-screen requests are not modelled; it runs no
process and no proxy, so the one-process lifetime and the proxy rule are
not tested here. Its clock is scripted (`advance`, `hold_clock`); nothing
waits in real time.

## Tests

- The surface suite on the fake; page text against 12 node lists in
  `tests/page_nodes/` and under random hostile input; views, actions,
  refusals and reports (harness-toolkit `tests/browser*.rs`).
- Through the host: one site a session approval, foreign frames, dialog
  cards, signed-in pages and the three-flag rule, helper sessions
  (harness-host `tests/browser_policy.rs`); takeover tokens, the person's
  refused sites, activity lines that never reach a request
  (`tests/browser_control.rs`).
- Compaction of older views (harness-compact `tests/page_views.rs`).
- Fixtures kits-browser, browser-control and browser-views.

## Not here yet

The real surface is the engine's: one browser process, a profile a
session, the page reader that hands over nodes, the driven window and
its takeover bar, and its run of the suite. File attach, saved sign-ins,
page pictures, the network view and local addresses by grant are later
features; the kit leaves room for each.

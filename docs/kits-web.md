# Tool kits: web and browser

What the two kits add to the frame in `kits.md`. A preset names them in
`[kits] use` as `web` and `browser`; both are offered only while the app
holds the web grant, and only where the host has the service behind them.

## Pieces

| Piece | Where |
| --- | --- |
| `WEB_SPECS`, `BROWSER_SPECS`, `screen_specs`, `SCREEN_NAMES`, `web_errors`, `browser_errors` | harness-core `kits::web` |
| `Egress`, `SearchProvider`, `FakeEgress`, `FakeSearch`, `WebKit`, `web_grants` | harness-toolkit `web` |
| The address parser and classifier | harness-toolkit `web::address` |
| `Surface`, `ScriptedSurface`, `BrowserKit` | harness-toolkit `browser` |
| The egress, search and surface suites | harness-toolkit `web::contract`, `browser::contract` |
| `WebKit`, `BrowserKit` in `Deps.kits` (deprecated: `Deps.web`, `WebDeps`) | harness-toolkit, harness-host `web` |

## The web grant

Saying yes to web access issues two standing grants together
(`web_grants`): fetch on the web, pages and search, without asking; and
act on any site, marked "ask first". The first lets the web tools and the
tools that open, read and close a page run. The second only ever makes
`page_act` ask: nothing but a session approval for one site lets it run.

| Scope | Id | Tools |
| --- | --- | --- |
| web | `pages` | `read_url`, `page_open`, `page_read`, `page_close` |
| web | `search` | `web_search` |
| site | the site's registered name | `page_act` |

## The web kit

| Tool | Input | Result | Effects | Runs |
| --- | --- | --- | --- | --- |
| `read_url` | `url`, `part?` | The title, the final address, then the page's readable text, in parts | untrusted content, outward | parallel |
| `web_search` | `query` | Up to five results: title, address, extract | untrusted content, outward | parallel |

Both are core tools. They run without asking under the web grant until
both session flags are set; from then on each call asks under the
three-flag rule, shows the whole address or query, and offers "once".
What either returns sets the untrusted flag.

- **`read_url`** looks its address up once, and only when it runs.
  `access` judges the address as text: it reads it apart, refuses
  anything but `https://`, and refuses an address literal or a local name
  that is never reached. It looks nothing up, so a call that is refused
  or denied sends no name anywhere. The run asks `Egress::check`, which
  applies the address rules and pins the network address, and reads from
  that pinned address (`Egress::read`). The name is never looked up
  again, so a name pointed elsewhere after the check is not followed. A
  name that answers with a private address fails as the run's result.
- **Address rules** (the service's, at every hop): secure addresses only;
  private, loopback, link-local and the other special ranges are refused,
  in every spelling, as are local names; a redirect is checked as the
  first address was.
- **Request rules** (the service's, for `read_url` only): read requests,
  no cookies or credentials, at most five redirects, capped size and time,
  and the site's crawler rules.
- **Who chose the address.** Crawler rules are obeyed when the model chose
  the address. An address that appears in a message the person wrote in
  that session is the person's own request and is read without that check
  (`Chosen::Person`). Only `user` events count: the host tells the kit
  what the person wrote when the message's event goes to the log, and
  again from the log when a session is loaded or forked. A message that
  was refused, or is still waiting behind a running turn, has no event
  and counts for nothing. An address in a tool result or in the
  model's words is the model's choice. The match is on the whole address
  after it is normalised (scheme and host in lower case, no fragment),
  never on a prefix.
- **Parts.** A page longer than the result cap is cut after a line where
  it can be; the header says `Part 2 of 5. Go on with part = 3.` The
  parts, end to end, are the page's text.
- **`web_search`** exists only where the host has a `SearchProvider`.
  Without one the tool is not registered, so it is in no tool list. Each
  result gets an equal share of the cap.
- **Errors**: `web.insecure`, `web.blocked_address`, `web.disallowed`,
  `web.too_large`, `web.not_text`, `web.failed`. A text that is no address
  at all (a user name in it, a space, no host) is `web.failed`.
- **Result meta**: `scope` (`pages` or `search`), `backend`, and `address`,
  `part`, `parts`, `chosen_by` for a read; `query`, `results` for a search.

## The browser kit

| Tool | Input | Result | Effects | Runs |
| --- | --- | --- | --- | --- |
| `page_open` | `url`, `page?` | The page: id, title, address, its text | untrusted content, outward | serial |
| `page_read` | `page`, `find?`, `part?` | The page as it is now, narrowed to lines holding `find` | untrusted content | serial |
| `page_act` | `page`, `ref?`, `action`, `text?` | What changed, then the page | outward, untrusted content | serial |
| `page_close` | `page` | `Closed p1.` | none | serial |

Open, read and act are core tools. Every result ends with the session's
open pages, so there are no tab tools.

- **Page text.** One line per element with its role and name; anything
  that can be acted on carries a ref, as `- link "Checkout" [ref=e7]`.
  Refs belong to the page's latest text: one from before the page changed
  fails with `browser.stale_ref` and a sentence that says to read the page
  again. Every action returns the page afresh.
- **`page_act`** takes `click`, `type`, `select`, `submit`, `back` or
  `scroll`. `ref` is needed for the first four; `text` for `type` and
  `select`, and `up` or `down` for `scroll`.
- **The scope of an action is the site the page is on when the call is
  made.** `access` asks the surface for the target: the site, the
  element's label and the page's state. The approval shows the site, the
  action, the element and any text, whole. The action then runs on that
  target, and the surface refuses it as stale if the page has changed
  since, so an approval for one site never acts on another.
- **Asking.** `page_act` asks at every autonomy level until the person
  allows the site for the session; the longest answer offered is "this
  session", never "always". Moving to another site is another scope and
  asks again. A strict session asks for every call, once at a time.
- **Refused before anyone is asked**: an unknown page, a stale ref, an
  element that cannot take the action, and typing into a password field
  (`browser.secret_field`).
- **The surface's rules** (`Surface`): a private profile per session, with
  none of the person's cookies, sign-ins or history, destroyed when the
  session is purged; at most three pages (`browser.too_many`; reusing a
  page with `page` is not a fourth); no downloads, uploads, file dialogs,
  clipboard, camera, microphone or location; all traffic under the web
  kit's address rules (`browser.blocked_address`).
- **Errors**: `browser.unknown_page`, `browser.stale_ref`,
  `browser.too_many`, `browser.blocked_address`, `browser.secret_field`,
  and `browser.failed` for a page that did not load or an element that
  cannot take the action.
- **Result meta**: `scope` (`pages`, or the site for an action),
  `backend`, `page`, `address`.
- **Every result ends with the open pages**, three at most by name and
  the rest as a count, so the line never crowds out the page's text.

## Computer control

Two names are kept so nothing else takes them: `screen_read` and
`screen_act`. `screen_specs` gives their specs, of kind `cell`; the host
registers neither, no kit offers them, and an app that registers a client
tool under either name is refused. Their inputs and effects are
placeholders until the kit is specified.

## In the host

`WebKit` and `BrowserKit` go in `Deps.kits`; the deprecated `Deps.web`
holds the same three optional services. Without `egress` there is no
web tool; without `search` no `web_search`; without `surface` no page
tool. A purge closes the purged sessions' pages, destroys their profiles
and forgets the addresses their person wrote.

## Choices worth knowing

1. **`Egress` has two calls, `check` and `read`**, where it had `search`
   and `read`: the read must use what was checked. Both are made when
   the call runs, the check first; before the person has allowed the
   call only the address's text is judged, because a lookup would carry
   a name the model chose out of the machine. Search moved to
   `SearchProvider`.
2. **Remembering a site.** An action on a page cannot be undone, and the
   frame offers only "once" for what cannot be undone. An access whose
   scope is a site is the exception: it is remembered as it says, for the
   session at most (`rememberable`). The approval still says
   `reversible: false`.
3. **`ref` is optional** in `page_act`, since `back` and `scroll` act on
   the page.
4. **`browser.failed`** is added to the browser's codes: without it a
   page that does not load and a click on a heading have no code.
5. **The classifier lives in the harness too.** The engine's egress is the
   one that protects the person. The tools refuse an address that is
   plainly private before they ask it, and the fakes use the same
   functions, so a fake refuses what the engine would.
6. **A site's registered name comes from the surface.** The fake takes
   the last two labels of the host; the engine uses the public suffix
   list.
7. **Calls of one model reply are judged together**, so a page read made
   in the same reply as the session's first file read runs; the next one
   asks.

## Tests

- Specs: flat, short, effects and scopes (harness-core `kits::web`), and
  the snapshot of every spec (`tests/specs.rs`).
- The address classifier as a table, the parser, and both under generated
  hostile text (harness-toolkit `tests/web.rs`).
- The egress suite, passed by the fake, and failed by a fetcher that
  looks the name up again; the search suite (`tests/web.rs`).
- The surface suite, passed by the scripted fake (`tests/browser.rs`).
- The tools: every error code, every field missing and malformed, parts
  that fit the cap and cover the page, the crawler-rules rule, and a
  golden file of the page tools' text (`tests/web.rs`,
  `tests/browser.rs`, `tests/snapshots/browser.txt`).
- The fixtures kits-web and kits-browser, replayed through the tools
  (`tests/web_fixture.rs`).
- A call that does not run looks no name up (`tests/web.rs`); results
  inside the cap whatever a surface lists (`tests/browser_caps.rs`).
- Through the host: the offer, the three-flag rule, a denied read that
  looks nothing up, the untrusted flag, crawler rules across a fork,
  `page_act` at each autonomy level, the refusals, purge, and the kept
  names (harness-host `tests/web_kits.rs`); the addresses a person wrote
  are the ones in the log (harness-host `web_tests`).
- Remembering a site (harness-policy `verdict_tests`).

## Not here yet

The real services are the engine's: egress with the address rules and a
local proxy, readable text, crawler rules, the browser backends and the
search provider. So are their tests: the suites above against the real
services, the integration cases against local pages, and the fuzz
targets. No built-in preset names `web` or `browser` yet.

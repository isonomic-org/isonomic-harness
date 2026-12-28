# Tool kits: web

What the web kit adds to the frame in `kits.md`, and what the web and
browser kits share. A preset names them in `[kits] use` as `web` and
`browser`; both are offered only while the app holds the web grant, and
only where the host has the service behind them. The browser kit is in
`kits-browser.md`.

## Pieces

| Piece | Where |
| --- | --- |
| `WEB_SPECS`, `BROWSER_SPECS`, `screen_specs`, `SCREEN_NAMES`, `web_errors`, `browser_errors` | harness-core `kits::web` |
| `Egress`, `SearchProvider`, `FakeEgress`, `FakeSearch`, `WebKit`, `web_grants` | harness-toolkit `web` |
| The address parser and classifier, `SiteRules`, the secret check | harness-toolkit `web::address`, `web::sites`, `web::secret` |
| The page cache and the rate window | harness-toolkit `web::cache`, `web::limit` |
| The egress and search suites | harness-toolkit `web::contract` |
| `WebKit` and `BrowserKit` in `Deps.kits`; `WebDeps.deny` | harness-host `web` |

## The web grant

Saying yes to web access issues two standing grants together
(`web_grants`): fetch on the web, pages and search, without asking; and
act on any site, marked "ask first". The first lets the web tools and the
tools that open, read and close a page run. The second only ever makes
`page_act` ask: nothing but a session approval for one site lets it run.

| Scope | Id | Tools |
| --- | --- | --- |
| web | `pages` | `read_url`, `save_url`, `page_open`, `page_read`, `page_close` |
| web | `search` | `web_search` |
| site | the site's last two labels | `page_act` |

## Site lists

A preset's `[web]` table (`presets.md`) holds `allow` and `deny`, each a
list of site patterns; the person keeps a list of refused sites of their
own (`Host::set_web_deny`, a press only), added to every session's deny.

- A pattern is a lower-case host name of two labels or more.
  `example.org` covers that name and every name under it; `*.example.org`
  only the names under it. A bad pattern fails the preset's load with
  `[web] allow: "com" is not a site name.`; at most 256 a list.
- A host is refused when a deny pattern covers it, or when the allow list
  is not empty and no allow pattern covers it. Deny wins.
- The tools check the first address before anyone is asked
  (`web.site_blocked`, `browser.site_blocked`); the service checks every
  redirect hop and every page request again. Search hits on refused sites
  are dropped, and the result says how many.

## The web kit

| Tool | Input | Result | Effects | Runs |
| --- | --- | --- | --- | --- |
| `read_url` | `url`, `part?`, `find?` | Title, final address, the page's readable text, in parts | untrusted content, outward | parallel |
| `web_search` | `query`, `recent?` | Up to five hits: title, address, extract | untrusted content, outward | parallel |
| `save_url` | `url`, `path` | `Saved report.pdf (1.2 MB, application/pdf) to Design/report.pdf.` | untrusted content, outward, modifies data | serial |

`read_url` and `web_search` are core tools; `save_url` is registered when
the kit has the file service (`WebKit::with_files`) and the egress
service saves (`Egress::saves`), and needs a folder the app may write. The
first two run without asking under the web grant until both session flags
are set; from then on each call asks under the three-flag rule, shows the
whole address or query, and offers "once". `save_url` asks every time,
shows the address, folder, file name and the 50 MB limit, and offers
"once". What any of them returns sets the untrusted flag.

### Addresses

- Trimmed; empty or over 2,048 bytes is `tool.input`. `https://` stays;
  `http://` and a bare host are read over `https` (the address line says
  `(read over https)`); any other scheme is `web.insecure`.
- A control character, space, backslash, user name or password, empty
  label, or bad port is `web.failed`. The host is lower-cased and the
  fragment dropped; that normal form is what the card shows, what the
  cache and the rate window key on, and what "who chose" compares.
- Private, loopback, link-local and the other special ranges, in every
  spelling, `localhost`, one-label names and the local suffixes are
  refused as `web.blocked_address` before anything is looked up.
- **The service's rules** (`Egress`, in the suite): one lookup, the first
  eight answers judged and the first pinned; one private answer refuses
  the host; a host that once answered public and later private stays
  refused; the read connects to the pinned address and never looks the
  name up again; every redirect hop is judged the same way.
- A text that looks like a key, a token or a private key, or a
  credential-named parameter holding a value the session read as private
  data, is `web.secret_in_address`; the refused text is in no error,
  card or log field. Address lines hide credential-named values as
  `<hidden>`. A result reads private data when its tool says so or its
  access adds it (a page of a site the person signed in to); the web and
  browser kits share one store of those values, so `read_url`,
  `save_url`, `page_open` and `web_search` refuse the same ones. On
  load, every page call after a sign-in counts, since the log does not
  hold what a call's access added.
- A site pattern with letters outside a to z is kept in its `xn--` form,
  as hosts are compared; a letter whose form is not certain (one the name
  mapping changes, a mark, an upper-case one) is refused, never guessed.

### Reading

- **Fetch rules** (the service's): one GET a hop, no cookies,
  credentials or referrer; 30 s to the last byte; a declared body over
  5 MiB is `web.too_large` before a byte is read, an undeclared one is
  cut there and says so; HTML and text kinds only (`web.not_text`); a
  status of 400 or more is `web.failed` with the status.
- **Redirects**: at most five. A call the person allowed follows the same
  site only (`web.redirected` names the other site, which is never
  reached); a loop, a missing target or a sixth hop is `web.failed`.
  Such a call takes no kept page that was redirected, and a change of the
  site lists empties the kept pages.
- **Saving** obeys a site's crawler rules as reading does: unless the
  person wrote the address.
- **Readable text** (the service's): headings, lists, links with whole
  addresses, tables and code marked as text; scripts, styles, frames and
  hidden elements left out. Only text hidden by an inline style or an
  attribute is dropped: **text hidden by a style sheet stays**. The main
  or article element when there is one, else the body without navigation.
- **Parts**: the cap is the smaller of the session's result cap and
  4,096 bytes (2,048 on the smallest profile), never under 1,024. The
  body is cut after a line where it can be; the header says
  `Part 2 of 5. Go on with part = 3.`; the parts end to end are the text.
- **`find`** keeps the matching lines, each once, as `N| line` where N is
  the part it is in. A call with `find` or a later part uses the page
  cache (8 pages, 2 MiB, 15 minutes a session, memory only) and says
  `cached: true`; a first read always fetches.
- **Script hint**: a page that holds almost no text but large scripts
  ends with a line saying the page needs scripts, and to open it with
  `page_open` when the session has the browser.
- **Rate**: ten calls a minute a host (`read_url` and `save_url` share
  it) and ten searches a minute; then `web.rate_limited` with the wait.
- **Who chose the address.** Crawler rules are obeyed when the model chose
  the address. An address in a message the person wrote in that session
  (the last 256) is the person's own request and is read without that
  check (`chosen_by: "person"`, which a reload keeps). Unreadable rules
  disallow; a missing rules file allows. The browser applies none.

### Search

`web_search` exists only where the host has a `SearchProvider`. `recent`
is `day`, `week`, `month` or `year`; the meta says whether the provider
applied it. Hits that do not parse, repeat, or sit on refused sites are
skipped; five at most are printed, each with an equal share of the cap
and its date when it has one.

### Codes and meta

- **Errors**: `web.insecure`, `web.blocked_address`, `web.disallowed`,
  `web.too_large`, `web.not_text`, `web.failed`, `web.site_blocked`,
  `web.rate_limited`, `web.redirected`, `web.secret_in_address`, and the
  files kit's codes for `save_url`'s path.
- **Meta**: `scope` (`pages` or `search`), `backend`; for a read
  `address`, `part`, `parts`, `chosen_by`, `redirects`, `cached`, `cut`;
  for a search `query`, `results`, `recent`, `recent_applied`; for a save
  `path`, `bytes`, `content_type`.

## Computer control

Two names are kept so nothing else takes them: `screen_read` and
`screen_act`. `screen_specs` gives their specs, of kind `cell`; the host
registers neither, no kit offers them, and an app that registers a client
tool under either name is refused.

## In the host

`WebKit` and `BrowserKit` go in `Deps.kits`; `WebDeps` holds the three
optional services and the person's refused sites at start. Without
`egress` there is no web tool; without `search` no `web_search`; without
a saving service no `save_url`; without `surface` no page tool. A purge
closes the purged sessions' pages, destroys their profiles and forgets
the addresses their person wrote and the private values they read.

## Choices worth knowing

1. **`read_with` is the one read.** The tools call
   `Egress::check` and then `read_with` with the follow mode and the
   session's site lists; `read` is kept for older engines.
2. **Remembering a site.** An action on a page cannot be undone, and the
   frame offers only "once" for what cannot be undone. An access whose
   scope is a site is the exception: it is remembered for the session at
   most. The approval still says `reversible: false`.
3. **The classifier lives in the harness too.** The engine's egress is the
   one that protects the person. The tools refuse an address that is
   plainly private before they ask it, and the fakes use the same
   functions, so a fake refuses what the engine would.
4. **A site is its last two labels** in the harness and its fakes; the
   harness holds no suffix list, which is why a pattern needs two labels.
5. **Calls of one model reply are judged together**, so a page read made
   in the same reply as the session's first file read runs; the next one
   asks.

## Tests and the fakes

- Specs: flat, short, effects and scopes (harness-core `kits::web`,
  `tests/specs.rs`).
- The parser and classifier as tables and under random hostile text;
  site lists; secrets; parts and `find`; the cache; the rate window
  (harness-toolkit `tests/web*.rs`).
- `web::contract::egress` and `search_rows` return a `Ran`:
  `assert_complete` passes when every row ran or is named as skipped,
  the canary first. `FakeEgress` runs every row; its HTML reader is a
  subset (the elements of `tests/pages/`), and an engine runs its own
  reader over those pages. A backend names a skipped row and why.
- Through the host: the offer, the three-flag rule, site lists before
  any ask, redirects after an approval, who chose across a reload,
  searches asking with their words, saves asking every time
  (harness-host `tests/web_kits.rs`, `tests/web_policy.rs`).
- The fixtures kits-web and web-chosen.

## Not here yet

The real services are the engine's: egress with the address rules and a
local proxy, the HTML reader, crawler rules, saving, the search provider,
and their runs of the suites. No built-in preset names `web` yet.

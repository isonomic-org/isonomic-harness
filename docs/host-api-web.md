# harness-host API: web and browser

The calls, types and wire methods of the web and browser kits, as built.
The kits themselves are in `kits-web.md` and `kits-browser.md`.

## Calls

| SDK call | Host method | Who may call | Effect |
| --- | --- | --- | --- |
| `browser.take_over(session, page, user_action_token)` | `browser_take_over(caller, session, page, token)` | shell; the owning first-party app | Needs a token for `Target::BrowserTakeOver { page }` (10 s), else `MissingUserAction` and nothing is written. Holds the browser and writes `browser.person_control { page, on: true }`. |
| `browser.hand_back(session, signed_in?)` | `browser_hand_back(caller, session, signed_in)` | as above; the engine with `None` | Releases the hold and writes `{ page, on: false, site, signed_in }`; `None` takes whether a secret field got input. Nothing held: writes nothing. |
| `browser.show(session, page, visible, user_action_token?)` | `browser_show(caller, session, page, visible, token)` | as above | Shows the page's window (a token for `Target::BrowserShow { page }` needed) or hides it. No event. |
| `browser.pages(session)` | `browser_pages(caller, session)` → `Vec<BrowserPage>` | owner app, shell | The open pages: `{ page, title, site, signed_in, held }`. |
| `web.set_deny(session, patterns, user_action_token)` | `set_web_deny(caller, session, deny, token)` | shell | Replaces the person's refused sites for every session from its next call, the browser's included. A token for `Target::WebDeny` (120 s) minted in `session`, else `MissingUserAction`; a bad pattern is `InvalidInput` with its text. No event. |

A host without a browser answers the `browser_*` calls with
`HostError::Tool { code: "kit.unavailable" }`; a surface's refusal (an
unknown page, nothing to hold) is `HostError::Tool` with the surface's
code and sentence.

## Types and fields

| Item | Meaning |
| --- | --- |
| `BrowserPage` | One open page for the app's list. |
| `WebDeps { egress, search, surface, deny }` | The three optional services and the person's refused sites at start. |
| `Target::BrowserTakeOver`, `Target::BrowserShow`, `Target::WebDeny` | What a press's token is minted for; each covers only an equal target (and page). |
| `Access.adds` | Effects one call has beside its tool's: a page of a signed-in site also reads private data. `Access::narrow` returns them after the narrowed list. Not serialised. |
| `ToolCtx.approved` | A person allowed this very call; `read_url` then follows the same site only. Not serialised. |
| `LiveDelta.kind = activity` | A page call's one-line status, before (`Clicking button "Pay" on shop.example`) and after (`…: done`, `…: failed`). Never logged. |
| `WebKit::with_files`, `WebKit::sites`, `WebKit::private_store`, `WebOpen`, `BrowserKit::tools_for`, `opened`, `controlled`, `signed_in`, `line`, `saves`, `resite`, `share_private` | How the host builds, opens and feeds the kits. |
| `PrivateStore` | The values private results showed, per session: the web kit's, which the host gives to the browser kit, so `page_open` refuses them too. |

## Engine traits

| Trait | Method | Meaning |
| --- | --- | --- |
| `Egress` | `read_with(at, ReadHow)` | Read under a follow mode and the session's site lists; the tools call only this. `read` is kept. |
| `Egress` | `save(at, chosen, sites, to)`, `saves()` | Stream a body into a new file, never leaving one on failure, obeying a site's crawler rules unless the person chose the address; whether that is built. |
| `SearchProvider` | `search_recent(app, query, max, recent)` | Search with a recency word, saying whether it was applied. |
| `Surface` | `text`, `console`, `sites`, `hold`, `release`, `held`, `show` | The readable text, the console, the site lists, the person's hold, the window. Each has a default for older backends. |
| `Surface` | `target`, `act`, `open`, `read` | `Target` carries the frame's site and a held dialog; `Acted.changed` is written by `report::changed`; `View.text` by `browser::text::render`, and `View` carries `dialog`, `loading`, `blocked`, `new_errors`, `frame_sites`. |

The engine runs `web::contract::egress`, `search_rows` and
`browser::contract::run` against its services, naming every skipped row.

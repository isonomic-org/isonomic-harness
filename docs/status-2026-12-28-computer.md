# Status: 28 December, computer use

Moved from `status.md`, newest first.

## 2026-12-28: computer use (package 11)

Built: schema revision 12 (`step.start.vision`); the `computer` kit
(`harness_senses::screen`: `Desktop`, `ComputerKit`, `ScriptedDesktop`,
the contract suite and its canaries, nine tools) and pictures sent to a
model that reads images (`harness_log::pictures`). Fixtures
`senses-screen`, `senses-picture` and `senses-picture-vision`, all three
in the rerun skip list. See `kits-computer.md`.

Deviations:

- Reused instead of added: `privacy::SCREEN_TOOLS` (no `SCREEN_TEXT`),
  the senses error codes, the `contains_screen` tagging of
  `history/outside.rs` (no `pictures::has_screen`), and package 10's
  `ModelCaps.vision` and `ScriptedModel::with_vision`; the caps reach
  `Config` in `start.rs`.
- `Part::Image` keeps package 10's `width` and `height` beside `name`.
  An image part counts 0 as a part and 1,200 tokens once per request
  that keeps it; the view adds the kept ones per reply step.
- New `PrefixReason::Pictures`: an older picture leaving the request is
  a known change of its leading part.
- A point needs the app's latest view as well as its picture (`Read the
  window first, then look at it.`). A drag's `to` point shows as "a
  point in picture pN". `clipboard_write` does not count toward the 30.
- `ComputerKit::stops_calls` is true. In the fake, a later step of a
  batch with no element goes on in a window that changed (rule 30.5).
- On the Intel profile the 2 KiB spec budget leaves `screen_wait` out:
  a budget of 4 offers three tools there (the core test of `admit`
  still gives four).
- Reading tools' cards (strict) do not resolve the app: an excluded app
  read in strict asks, then refuses.
- T-CMP-27-3 is a host test (`computer_turn.rs`, a restart); the testkit
  test checks the tag on every fixture request instead.
- `senses-screen` and `senses-picture` are revision 4 (framed sessions).
  The fixtures are written by hand from the kit's results over the host
  tests' desktop; the region picture's text is given in p1's pixels.
- Extra public items: `PictureAsk::region`, `fake::Win::new`,
  `ScriptedDesktop::{value, running}`, `screen::contract::{NOTES, KEYS,
  wait}`, the testkit's `Ctx.vision` and fixture functions.
- `screen/lists.rs` holds system identifiers of other makers' apps, as
  the plan's lists do.
- The first host test commit was not clippy-clean; the next fixes it.
- Fix round 1. A picture's attachment text is escaped and starts with
  the first line of rule 27.1, and a request frames and defuses the
  attachment text of a tool that takes in outside content as it does
  the result's text (`view/live.rs`); only the two picture fixtures'
  requests change. A batch's meta `ran` counts the failed step as the
  live count does (rule 30.6), and the new meta key `failed_code` lets
  `Kit::open` find the latch of a batch that stopped after a step ran
  (rule 28.6 reads only an error result). The first line is one
  constant, `harness_core::kits::computer::READ_FROM_SCREEN`.
- `senses-screen` puts the blocked key in the batch's reply and the
  latched click in the stopped action's reply, with shorter texts, to
  stay under the 20,480-byte limit.

API changes other repositories must follow: `step.start.vision`
(revision 12); `harness_loop::Config.vision` (struct literals must name
it); `Part::Image.name`; the engine implements `Desktop`, registers
`ComputerKit` and calls `changed` and `restore_clipboard`.

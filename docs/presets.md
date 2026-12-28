# Presets

A preset is a TOML file that composes a session. Apps choose settings only
through presets; reusable behaviour (titles, continue, context, keeping
refusals out of history) lives in the harness. Reference presets:
`crates/harness-preset/presets/` (`chat`, `assistant-panel`, `dictation`, `test`).

`harness_preset::parse` never fails. A preset with errors comes back with
no `Preset` and its diagnostics (a dotted key path, or `line:column` for a
syntax error), so the host keeps it listed. Warnings do not block. Unknown
keys are errors.

| Key | Default | Meaning |
| --- | --- | --- |
| `id`, `version` | required | Lowercase name; version 1 or more. The host namespaces app presets. |
| `name` | the id | Display name. |
| `class` | `interactive` | `interactive`, `autonomous`, `delegated`. The host refuses the last two in Milestone 0. |
| `[persona] name, prompt` | none | The persona's prompt is the first section of the system prompt. |
| `[[prompt]] id, text` | none | More sections, in order. `system(preset)` is every section joined by a blank line. The section with the id `tools` is included only while the session offers tools; when the offered tools change that, a new `system(preset)` is recorded and later requests use it. |
| `[model] id, max_output_tokens, reasoning, title_model` | `local:default`, 4096, `off`, none | `reasoning`: `off`, `low`, `medium`, `high`. `title_model`: the small model for titles on the Low profile. |
| `[tools] allow, client` | `[]`, `true` | Engine and toolkit tools by name; whether the app's client tools are offered. |
| `[kits] use` | `[]` | Kits whose tools the session may be offered (`docs/kits.md`), one of `harness_core::offer::KITS`, among them `connectors`. The tools section of the system text ends with the line naming the tools left out by bytes, only when something is left out (`docs/tools.md`). The connection tools may also be named in `tools.allow`. |
| `[display] tools, enabled` | `[]`, `true` | Display widgets the model may show inline (`docs/display.md`), by name; each must be a known display spec, at most 5 in an interactive preset, and a duplicate warns. They are not listed in `tools.allow`. Offered only when `enabled` and `display_capable` holds for the session's profile and model. |
| `[ask] tools, enabled` | `[]`, `true` | Ask widgets the session may register (`docs/ask.md`), by name; each must be a known ask spec, at most 5 in an interactive preset, and a duplicate warns. `ask_user` is not one: it is an engine tool in `tools.allow`. The app registers them as client tools; they are kept only when `enabled` and `display_capable` holds for the session's profile and model. |
| `[display] found`, `[ask] found` | `[]` | Widgets of the widget tier, by name, each in its own tier (`tools` takes core widgets only, `found` the tier only; the other is an error); a duplicate warns. Not offered on every step: the model finds one at a time with `find_widget` (`docs/components.md`). |
| `[display] max_per_turn`, `[ask] max_per_turn` | the harness's 3 and 2 | Fewer shows or asks a turn: 1 to 3 and 1 to 2. Any other value is an error. |
| `[skills] use, save` | `[]`, `false` | Skills offered (`docs/skills.md`): roots (`bundled`, `app`, `personal`) and skill names; named skills are listed first. `save = true` offers `skill_save`, which always asks and saves a skill that is off. A `[[prompt]]` section may not use the id `skills`. |
| `[memory] enabled, tools` | `false`, all three | Memory across sessions (`docs/memory.md`). `enabled` places the memory block in each turn's context and offers the memory tools the app's grant allows; `tools` narrows them to some of `memory_search`, `memory_write`, `memory_forget` (an unknown name is an error at `memory.tools[i]`). They are not listed in `tools.allow`. |
| `[web] allow, deny` | `[]`, `[]` | Site patterns for the web and browser kits (`docs/kits-web.md`, "Site lists"): `example.org` covers it and every name under it, `*.example.org` only the names under it. Empty `allow` means any public site; `deny` wins, and the person's own refused sites are added to it. A bad pattern fails the load, at most 256 a list. |
| `[capture] kinds, roles, max_ms` | `[]`, all three, none | What the person may record in the session (`docs/captures.md`). `kinds`: `dictation`, `voice_input`, `meeting`, `screen_watch`; interactive presets only. `roles`: the speech models to use, best first (`accurate`, `fast`, `wide`); the first one the machine has is taken. `max_ms`: a shorter longest time than the kind's own. |
| `[capture] screen_watch_max` | 43200 | The longest screen watch in seconds, 60 to 43,200 (`docs/screen.md`). |
| `[capture] partials` | true | Words so far are shown while a person speaks, where the model and the speech role allow it. |
| `[capture] avoid_bluetooth_input` | true | A wired or built-in microphone is chosen over a wireless headset's, whose input lowers its sound. |
| `[capture] echo_cancel` | none | `auto`, `on` or `off`: whether the computer's own sound is taken out of the microphone's; none leaves it to the kind. |
| `[capture] vad_start`, `vad_end` | 50, 35 | The voice-activity levels, in percent, at which speech starts and ends; 10 to 90, `vad_end` at most `vad_start`. |
| `[capture] target`, `deliver` | `stop`, `insert` | A dictation's text goes to the field in front at the stop (`start`: the one at the start); `copy` puts it on the clipboard instead of typing it (`docs/dictation.md`). |
| `[capture] spoken`, `polish` | `layout`, `rules` | Which spoken commands run (`layout`, `all`, `off`); how the text is cleaned up: by the rules, by a model (`model`), or by a model only when that is quick enough (`auto`). |
| `[capture] redeliver_ms` | 600000 | How long a dictation may be typed again with paste last, 0 to 86,400,000. A dictation lasts at most 1,200,000 ms, a voice input 120,000. |
| `[limits] tokens, steps, wall_ms, cost_micros` | unlimited | Per turn. An app's preset may only tighten the host's ceiling. |
| `[limits] wrap_up` | `false` | One last reply, with no tool call, when the step limit ends a turn whose last reply asked for tools (`docs/runtime.md`). |
| `[policy] autonomy` | `supervised` | `strict` (any effect asks), `supervised`, `trusted` (outward runs unless the three-flag rule applies; code still asks). May only tighten the ceiling. |
| `[policy] allow_outward` | `[]` | Outward tools pre-approved; each must be in `tools.allow`. Never overrides the three-flag rule. An app's preset may set it only where the host's ceiling is `trusted`. |
| `[policy] approval_timeout_ms, hang_ms, max_delegation_depth` | 600000, 300000, 1 | Approval expiry (a denial), the watchdog's hang limit, delegation depth (0 to 4). |
| `[policy] client_timeout_ms` | 60000 | A client call other than an ask must be answered within it of being sent, connected or not, else it ends as a `timeout` with `client.timeout`. A call whose app is gone ends at it with `client.gone`. The `chat` preset sets 600000, so an open ask survives a window restart. |
| `[policy] max_calls_per_step` | 8 | The most tool calls of one step that run (1 to 64); the rest end `tool.too_many`. Once a call is denied, the step's other calls to that tool (on the same folder or site, for a kit tool) that would ask end denied without asking, and their open approvals close. |
| `[policy] deny` | `[]` | Deny rules, `deny = [{ tool = "write_file", pattern = "Design/secret/*" }]` (`tool` may be `*`; in a pattern `*` is any run of characters, `?` one, case ignored): a call of the tool on a subject that matches is refused before anything is asked (`policy.denied`); pattern `*` keeps the tool from being offered. An earlier allow never beats one. See `docs/permissions.md`. |
| `[context] link, date, language, location` | `true`, `true`, `true`, `opt_in` | The context link. `location`: `opt_in` (only when the person opted in) or `never`. |
| `[context] instructions, instruction_names` | `false`, `["AGENTS.override.md", "AGENTS.md"]` | Place the linked folders' instruction files (`docs/memory.md`). Names: 1 to 4, each 1 to 64 bytes, no `/` or `\`, unique without case. |
| `[context] screen` | `off` | `off`, `on_ask` (the person's input asks for the screen) or `watch` (every turn while a screen watch runs, else as `on_ask`). Interactive sessions only (`docs/screen.md`). |
| `[post_turn] title` | `auto` | `off`, `auto`, `model`, `heuristic`. `auto`: heuristic on Intel; `title_model` (or the heuristic) on Low; the reply model elsewhere. |
| `[compaction] budget_tokens, trim_over_bytes, head_bytes, tail_bytes, summaries, keep_turns` | 24000, 8192, 2048, 1024, `profile`, 4 | Trim first (older views of a page first, to 160 bytes); `summaries`: `off`, `profile` (not on Intel), `on`. |
| `[[wake]] on, spec` | none | Autonomous only: `schedule`, `trigger` or `channel`, and its spec. |

## `[delegate]`

How many helpers a session may start and how much of its turn's limits
each may use (`docs/agents.md`). Every key is optional.

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `share_percent` | 25 | 5 to 100 | share of the parent's turn limits for one helper |
| `max_children` | 2 | 1 to 4 | helpers at once in one session tree (the profile may allow fewer) |
| `max_per_turn` | 6 | 1 to 20 | helpers one turn may start in all |
| `steps` | 30 | 1 to 200 | the most steps of a helper |
| `wall_seconds` | the profile's | 60 to 7,200 | a helper's wall-time limit |

The kit `agents` in `[kits] use` offers `delegate_task`. The built-in
preset `delegate` is a helper's: class `delegated`, the helper persona,
`todo`, `now`, `skill_view`, `skill_search` and `result_read`, no ask,
display or client tools, no memory, no title.

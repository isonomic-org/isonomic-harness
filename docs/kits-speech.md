# The speech kit

`harness_senses::speech::SpeechKit`, kit name `speech`. The host makes it
when a senses kit's listener or a speaker is there (`MemoryHostBuilder::
speaker`); an engine builds it with `SpeechKit::new(FolderAudio::new(fs))
.listener(l).speaker(s)`. Without linked folders it has no
`audio_transcribe`.

## `audio_transcribe`

`path` (a linked folder's name, then the path in it), `start` (second,
default 0) and `limit` (seconds, default 300, at most 900). Effects: reads
private data, ingests untrusted content; scope `folder`; serial.

```text
audio 00:00-05:00 of 1:02:10, language en
[00:00] Welcome everyone.
[00:12] First item is the budget.
more: start=300
```

- The path is resolved by the files kit's rules (`FolderAudio`); a path
  outside the linked folders is refused and the listener is not asked.
- The role is the first installed local one in the order `accurate`,
  `fast`, `wide` that may start: `speech.no_model`, `speech.memory`.
- A capture that has the speech worker: `speech.busy`. So are four file
  jobs already waiting.
- An empty range says `(no speech)`; an unknown language `language
  unknown`. Times are `transcript::render::clock`.
- The tool does not cut its result: the shared result limit does, and
  the whole text stays readable behind `result_read`.
- Meta: `from_s`, `to_s`, `total_s`, `language`. No capture event is
  written.
- A cancelled call asks the listener to cancel the file job
  (`Listener::cancel_file`), then ends cancelled.

## `speak`

`text`, at most 2,000 characters. Scope `audio:speaker`, no declared
effect: a held grant on the speakers allows it at every level and under
any flags, and without one a forged call is denied.

- Over 2,000 characters: `speech.too_long`. Nothing left to say once
  the text is reduced for speech (`harness_core::speech_text`):
  `speech.empty`. A capture listening: `speech.capturing`. No voice, or
  the app's voice is gone: `speech.no_voice`. Three utterances of the
  session queued or playing: `speech.busy`.
- The voice and rate are the app's (`Host::set_voice`); the model cannot
  choose them.
- Result: `speaking: 182 characters, about 13 s`, never the text. Meta:
  `chars`, `ms`, `utterance` (the call id).

## The speaker

`Speaker` (`voices`, `speak`, `stop`, `busy`, `forget`) says text aloud
on this machine; no method mutes or changes the volume, and no text goes
to another device. `validate` checks one `SpeakSpec` and clamps its rate
to 50 to 200 percent. `ScriptedSpeaker` is the fake; `speech::contract`
is the suite every speaker passes: one `Ended`, last; `stop` and
`forget` end it `Stopped`; `Remaining` never grows; at most three per
session; dropping the stream stops nothing.

## Read aloud

- `Host::read_aloud(caller, session, message)`: the owner reads one of
  its assistant messages aloud. Its speech text is cut into segments
  (`read_aloud_plan`), said one after another as `read-<seq>-<n>` in the
  app's voice; the next is queued when 15 seconds or less are left of
  the current one. Any other reading is stopped first.
- `Host::stop_reading`, a capture start, an archive and a purge stop it.
- `Update::Speech(SpeechUpdate {message, phase})`: `Reading` at the first
  sound, then `Done` or `Stopped`. Live only.
- Reading writes no event, sets no flag and makes no audit record.
- `Host::voices` lists the installed voices; `Host::set_voice(caller,
  voice, rate)` sets the calling app's own (`InvalidInput` for a voice
  that is not installed; the shell has none).

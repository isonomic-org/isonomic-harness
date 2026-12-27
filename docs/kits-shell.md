# The shell kit

Four tools over the host's `ExecBackend` (`ShellKit` in `Deps.kits`, or
`MemoryHostBuilder::exec`; `ScriptedExec` is the fake), specified in
`harness_core::shell::SHELL_SPECS`. All are serial and act on the linked
folder a command starts in. The frame they follow is `docs/kits.md`; the
permission rules are `docs/permissions.md`.

| Tool | Input | Result | Effects |
| --- | --- | --- | --- |
| `run_command` (core) | `path`, `command`, `wait_seconds` (default 10; 0 starts it in the background; at most 120), `input` | The exit code and output; or a process id and the output so far | every effect |
| `process_read` | `process`, `wait_seconds` (0 to 60) | The output since the last read, and whether it has ended | reads private data, ingests untrusted content |
| `process_stop` | `process` | "Stopped", with the last output | none |
| `process_write` | `process`, `text`, `key` | What the process wrote after the input | every effect |

## Offer and asking

- **Offered** to interactive sessions whose app holds the grant to run
  commands in a folder. Without it no shell tool is offered, the three
  process tools included. A backend on Windows is not registered: the
  danger reader has no splitter for its shell yet.
- **Refused before any approval**: a command over 2,000 characters
  (`shell.too_long`), an empty one, a hidden character in a command, path
  or text (`tool.input`), a `path` outside the session's folders, and the
  command floor (`shell.forbidden`, `docs/permissions.md`).
- **Every command asks on the person's machine**, under `executes_code`,
  or `three_flag` once both session flags are set, and offers "once"
  only. The card shows `Command` (whole), `Folder`, `Keeps running` (wait
  0), `Takes input` (input true) and the danger `Warning`s. A backend
  that confines exactly runs commands without asking when it has no
  network.
- **A write asks like a command**, a lone `ctrl-c` or `ctrl-d` included.
  Its card shows `Process`, `Running for`, `Waiting on` (the last lines
  the process wrote), `Text`, `Key`, a note that the process may have
  changed since its command was approved, and any warning for the typed
  text. `process_read` and `process_stop` do not ask outside strict.

## Results

One text block that fits the cap: a first line, then a labelled output
block (`Output:`, `Output so far:`, `New output:`, `Last output:`).

| Case | First line |
| --- | --- |
| Ended | `Exit code 3.` |
| Past its wait | `Still running after 10 s, as process p1. Read more with process_read; end it with process_stop.` |
| Wait 0 | `Started as process p1. Read it with process_read; end it with process_stop.` |
| Seen waiting | `Waiting for input after 0 s, as process p1. Answer with process_write.` |
| A read | `Process p1 is still running.`, `is waiting for input.`, `ended with exit code 0.`, `was ended at its time limit (3600 s).`, `was ended after 900 s with no output.`, `was stopped by the person.` |
| A write | `Sent to process p1.`, then the read's state line |

Output is cleaned first (`shell::clean`: terminal controls, carriage
returns and backspaces resolved, invalid text replaced). Output that does
not fit keeps its head and tail (40 to 60) around the line `[N bytes left
out here. Read all of it with result_read <call>.]`: the whole text goes
to the host's result store, kept under the call's id. Without a store the
line says to send long output to a file. The backend keeps the last
256 KiB of each process and counts the rest.

**Meta**: `scope`, `backend` (`host` or `cell`), `enforcement`,
`processes` (`{process, command}` of what runs), and when they apply
`path`, `exit_code`, `process`, `terminal`, `waiting`, `ended`, `kept`
(the kept result's id), `lost` (ids a restart ended), `refused` and
`limits` (on the first result of a session: `{life_s, silence_s,
kept_s}`).

## Processes

- At most four run per session (`shell.too_many`: `Four commands are
  already running: p1, p2, p3, p4. Stop one first.`). An id the session
  does not have is `shell.unknown_process`, which says why when the kit
  knows: `p1 ended when the app restarted.`, `The person stopped p1.`,
  `p1 ended and its result is no longer kept.`
- **Limits** (`ExecBackend::limits`, defaults): a process is ended 3,600 s
  after it started, after 900 s with no output, read or write, and an
  ended one nobody read is forgotten after 1,800 s.
- **Input**: a command started with `input` true gets a terminal when the
  backend has one, else a pipe (and a trailer says so). Keys: `enter`,
  `none`, `tab`, `escape`, `up`, `down`, `ctrl-c`, `ctrl-d`; on a pipe
  `ctrl-c` is the interrupt signal and `ctrl-d` closes the input. Writes,
  reads and stops of one process queue one after another.
- **Waiting**: a process with a terminal is seen waiting when it is
  blocked reading it, or, for a backend that cannot tell, when its last
  output is an open line after 3 s of silence. A run with input, a
  waiting read and a write return as soon as it is seen.
- **A password prompt is the person's**: a write to a process whose last
  line asks for a password or passphrase is refused without asking
  (`shell.secret_prompt`: `p1 is asking for a password. The person can
  type it; wait with process_read.`). The check is made when the card is
  built and again just before the text is sent.
- **Typed text is held to the floor**: text for `process_write` is read
  as a command, whole and line by line. A line the command floor forbids
  is refused before any card (`shell.forbidden`, the floor's sentence),
  and a deny rule on `process_write` or `run_command` matches each simple
  command in it.
- **A waiting read** ends at the first output, at the end, at its wait, or
  when the person sends a message (`Host::send` calls `ShellKit::heard`).
- **Stops**: a cancelled call ends the command it waits on and has one
  result, cancelled. Purge, archive and shutdown end every process of the
  sessions (`ExecBackend::end`).
- **A restart** ends every process: the next shell result of a loaded
  session says `Processes from before the restart are gone: p1, p2.` once,
  from the log alone (`shell::open_processes`).

## The host around the kit

- **Notices.** A process that ends while no call waits on it
  (`ExecBackend::take_ended`) is written as `process.ended` (no output),
  at once when no step is open, else when the step ends. The next request
  carries `[Process p1 ended with exit code 1. Read its output with
  process_read.]` as the person's text.
- **The shell line.** A session offered `run_command` has, in its system
  text before the skill catalog, `Commands run with sh on Linux, each in a
  fresh shell. Use the path field, not cd. Quote names with spaces.`
  (`shell_line(backend.shell(), backend.platform())`), written once.
- **The person's controls** (not tools; the shell or the owner app, else
  `NotFound`): `Host::processes` (`ProcessRow`s, `asks_secret` from the
  last line, looked at with `ExecBackend::glance`, so listing keeps no
  silent process alive), `stop_process` (records `process.stopped` once
  the stop worked; the model's next request says the person stopped it), `interrupt_process`,
  `read_process` (a look that moves nothing) and `type_to_process`, which
  needs a user-action token for the session and process
  (`Target::ProcessInput`), writes the text and Enter, keeps no echo, and
  records `process.typed` with the length only.
- **Live output.** The host watches the backend and sends
  `Update::Output(LiveOutput)` to the session's subscribers, at most one
  message per call every 250 ms and 16 KiB, dropping the oldest text when
  a view falls behind. Nothing is built with no subscriber, nothing is
  stored, and the log is the same with and without one.

## The contract

`shell::contract` is the suite every backend passes (32 cases), written
over plain shell commands so a real backend passes it as it is. A bench
says what it can do (`BenchCaps`: real commands, confinement, a terminal,
a clock it moves); a case it cannot run is skipped and counted
(`Report.skipped`). The fake passes every case it can run, and canaries
(backends broken one way each) each fail their case.

# Tools: commands

Running shell commands. Part of the [Tools](tools.md) specification; the rules for all tools are in its "Common rules".

## run_command

Runs a shell command in the workspace and returns its output.

```json
{
  "command":   "cargo test parse",
  "timeout_s": 120
}
```

| Argument | Required | Meaning |
|----------|----------|---------|
| `command` | yes | Command line, run with `sh -c`. |
| `timeout_s` | no | Seconds before the command is stopped, 1–600. Default 120. **(assumption)** Not with `background`. |
| `background` | no | `true`: start the command and return after 2 s; see [Background commands](#background-commands). Default `false`. |

- The command runs in the workspace directory. Each call starts there again;
  a `cd` does not carry over to the next call.
- Standard input is empty (`/dev/null`); a command that waits for input
  gets end of file instead of hanging.
- The environment is the server's without provider keys (RFC 0035; see
  [`config.md`](config.md), "run_command"), plus `PAGER=cat`,
  `GIT_PAGER=cat`, `GIT_TERMINAL_PROMPT=0` and `TERM=dumb`, so no pager or
  password prompt waits for input. **(assumption)**
- With `[sandbox] enabled`, the command runs inside `bwrap`: read-only
  outside the workspace, the scratch directory and the writable
  `extra_dirs`, with the user's secret places empty, and without network
  if so set (see [`config.md`](config.md), "Sandbox"). With a scratch directory (RFC 0029),
  `TMPDIR` and `SPRCODE_TMP` are its path, so `mktemp`, compilers and
  test runners put their temporary files there.
- The command runs in its own process group. On timeout or when the turn is
  cancelled, the group gets `SIGTERM`, and `SIGKILL` 2 s later (see
  [`tui-conversation.md`](tui-conversation.md), "Cancellation and exit"). Background processes the
  command started are stopped with it.
- When the shell exits, processes it left in the background get 0.5 s to
  finish writing output, then the whole group is stopped. So
  `sleep 30 & echo hi` returns at once; a server started with `&` does not
  outlive the call; `background` is for that. **(assumption)**
- Standard output and standard error are collected together, in the order
  they were written.
- The permission question shows the command exactly as it will run, with the
  working directory. How commands with `;`, `&&`, pipes and the like are
  matched against rules: [`config-permissions.md`](config-permissions.md), "Commands with several parts".

Result: the output, then a last line `exit code 0`. Output cut by the size
limit keeps its start and end (see [Result size](tools.md#result-size)), which
keeps both the first error and the final summary of a build.

- A non-zero exit code makes the result an error, so the TUI marks it `✗`;
  the output is the same.
- The model gets the output cleaned (RFC 0028); the TUI shows it as it
  was:
  - ANSI escape sequences and control characters other than newline and
    tab are removed.
  - A line redrawn with `\r` keeps its last state.
  - More than three identical lines in a row keep the first and
    `… same line 57 more times`.
  - More than 20 lines in a row that start with the same one of
    `Compiling`, `Checking`, `Documenting`, `Downloading`, `Downloaded`,
    `Fresh`, `Installing`, `Unpacking` keep the first 3, the last 3 and
    `… 213 more "Compiling" lines`. A line that mentions `error` or
    `warning` is never part of such a run.
- A timeout gives the output so far and `stopped after 120 s (timeout)`,
  as an error.
- A command ended by a signal gives `killed by signal 9`, as an error.
- A command that cannot be started (no `sh`) is an error.

Shown: the command; expanded: command, working directory and output.

Permission: each part of the command line, and the targets of its
redirections (see [Permissions](tools.md#permissions) and [`config-permissions.md`](config-permissions.md),
"Commands with several parts"). A redirection target `$TMPDIR/…` or
`$SPRCODE_TMP/…` (also `${…}`) is the path in the scratch directory, as
long as the command line names the variable nowhere else (no
`TMPDIR=…`, no `export`); otherwise it is only known when the command
runs, and asks.

Undo puts back the files of the workspace that a foreground command changed
(RFC 0066), except ignored and unreadable ones. Its other effects stay: a
commit, an installed package, a file elsewhere. The workspace is recorded
before and after the command, which waits for that at most 2 s each time (see
[`sessions.md`](sessions.md#what-commands-changed)).

## Changes of a command

The user sees which files a foreground command changed, with a diff
(RFC 0065), also when it failed, timed out or was cancelled. The model does
not get it. Shown is the difference of the two states recorded for undo
([`sessions.md`](sessions.md#what-commands-changed)); where nothing is
recorded, nothing is shown. So it covers the same files and leaves out the
same: ignored files, files outside the workspace, background commands. An
edit made by someone else while the command ran is in it.

- Each file is `created`, `changed`, `deleted` or `renamed` (a deleted and a
  new one with the same content). A `touch` is no change. Of the mode only
  the executable bit counts.
- A file without a diff says why: `binary`, `too large`, `diff too large`,
  `not compared` (no time left, or it cannot be read), `link, now TARGET`,
  `protected file` (one `read_file` may not read, also after the command
  renamed it), `may be older than the command` (moved in from elsewhere, or
  in view because an ignore file changed), `only hidden secrets changed`.
  `mode 644 → 755` can come with a diff.
- A file the command made ignored, and that is still there, is not listed.
- Secrets are replaced by placeholders (RFC 0030) before the contents are
  compared, so that one of several lines is found.

| Limit | Value | Beyond it |
|-------|-------|-----------|
| One file | 512 KiB | `too large` |
| Diffs of one command | 256 KiB | `diff too large`, with the line counts |
| Files | 200 | Only counted |
| Time | 1 s, after the state | `not compared` |

They are part of the call's last event and of the session's log, and stay
there when undo no longer goes back that far. Display:
[`tui-conversation.md`](tui-conversation.md), "Previews".

## Background commands

`run_command` with `background: true` starts a command that goes on after
the call: a development server, a watcher, a long build (RFC 0046).

```json
{"command": "npm run dev", "background": true}
```

- It is checked, asked about and started like any `run_command`: the same
  permission rules and question (it says `in the background, until stopped
  or the session ends` where the timeout would be), environment, sandbox,
  scratch directory and process group.
- The call returns after 2 s, or earlier when the command ends: `started
  bg1: npm run dev`, the output so far (cleaned as for the model), and
  `running; read it with command_output id = bg1`, or the exit state if it
  ended (an error when it is not `exit code 0`).
- Cancelling the turn during those 2 s stops the command again. After them,
  the end of the turn does not stop it.
- There is no timeout; `timeout_s` with `background` is an error (`timeout_s
  does not apply to a background command; stop it with command_output`).
- When its shell exits, what is left of its process group gets 0.5 s, then
  is stopped, as for a foreground command.
- **Ids** are `bg1`, `bg2`, … per session. A resumed session goes on after
  the highest id its log started, so an id in the history never names a
  newer command.
- **Limits:** at most 4 running at once; a fifth call is an error naming
  them. Each keeps the last 1 MiB of its output. The 16 newest are kept,
  running or ended; the oldest ended one is dropped first.
- **They end** with the session: when it is killed, when the server stops
  (both `SIGTERM` to the group, `SIGKILL` 2 s later), when `sprcode run`
  ends, and, once there is a `/clear`, with it. They do not end when a turn
  ends. If the server is killed without stopping its sessions (`SIGKILL`, a
  crash), a command in the sandbox ends with it (`--die-with-parent`); one
  outside it keeps running (see [`security.md`](security.md), "Accepted
  risks").
- The status box lists them, and the user can stop one there (see
  [`tui-status.md`](tui-status.md), "Status box"). The background box
  shows what they print (see [`tui-boxes.md`](tui-boxes.md), "Background
  commands"); what the user reads there still comes to the model.

## command_output

Reads the output of a background command since the last read, and whether
it still runs; or stops it (RFC 0046). Not checked by permissions: it only
touches commands this session started. It is offered in every request.

```json
{"id": "bg1", "wait_s": 10}
```

| Argument | Required | Meaning |
|----------|----------|---------|
| `id` | yes | The id `run_command` gave. |
| `stop` | no | Stop the command: `SIGTERM` to its group, `SIGKILL` 2 s later; the call waits for the end. Default `false`. |
| `wait_s` | no | Seconds to wait, 0–60, for new output or the end; with new output, 0.2 s more for the rest of the line. Default 0: return at once. |

Result: the output since the last read, cleaned and cut as for a command
(see [Result size](tools.md#result-size)), `(no new output)` when there is
none, then the state: `running`, `exit code 2`, `killed by signal 9`, or
after `stop`, `stopped: killed by signal 15`. When more than the kept 1 MiB
came since the last read, the first line is `… 1 951 425 bytes left out
since the last read; only the last 1 MiB is kept`. A command that ended
with another state than `exit code 0` gives an error result, unless it was
stopped by this call.

Errors: an unknown id (`no background command bg9: this session has bg1,
bg2`, or `none were started in this session`), `wait_s` out of range.

Shown: `command_output bg1` (`bg1 stop` with `stop`); the activity line
says `Reading the output of bg1…`.


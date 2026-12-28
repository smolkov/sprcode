# Commands

This file lists every command-line command of `sprcode`: syntax, options, output
and exit codes. What a command does in detail is described in the topic file
it links to.

Statements marked **(assumption)** need a decision from the user.

## Overview

| Command | Purpose | Details |
|---------|---------|---------|
| [`sprcode`](#sprcode) | New session in the current directory, attach the TUI. | [`sessions.md`](sessions.md), [`tui.md`](tui.md) |
| [`sprcode run`](#sprcode-run) | One-shot: run one task, print the result or a report, exit. | this file |
| [`sprcode new`](#sprcode-new) | New session, attach or leave it running. | [`sessions.md`](sessions.md) |
| [`sprcode attach`](#sprcode-attach) | Attach the TUI to a running session. | [`sessions.md`](sessions.md) |
| [`sprcode ls`](#sprcode-ls) | List sessions. | [`sessions.md`](sessions.md) |
| [`sprcode kill`](#sprcode-kill) | End a session. | [`sessions.md`](sessions.md) |
| [`sprcode send`](#sprcode-send) | Send a message to a session without attaching. | [`sessions.md`](sessions.md) |
| [`sprcode chat`](command-chat.md) | Chat with a session in the terminal, without the TUI, or answer the questions of sessions. | [`sessions.md`](sessions.md), "Questions" |
| [`sprcode models`](#sprcode-models) | List configured providers and models. | [`config.md`](config.md) |
| [`sprcode skills`](#sprcode-skills) | List the skills the current directory finds. | [`skills.md`](skills.md) |
| [`sprcode agents`](#sprcode-agents) | List the agents a workspace finds. | [`agents.md`](agents.md) |
| [`sprcode mcp`](#sprcode-mcp) | List, restart or stop the MCP servers of the user file; add or remove one. | [`tools-mcp.md`](tools-mcp.md) |
| [`sprcode permissions`](#sprcode-permissions) | List the saved "always" answers of a workspace, or all; remove one. | [`config-permissions.md`](config-permissions.md), "Saved rules" |
| [`sprcode commit`](#sprcode-commit) | Print a commit message for the staged changes of a repository, or with `-a` all changes of tracked files. | [`commit.md`](commit.md) |
| [`sprcode export`](#sprcode-export), [`sprcode import`](#sprcode-import) | Write a session to a file, add one from a file. | [`sessions.md`](sessions.md), "Persistence" |
| [`sprcode server`](#sprcode-server) | Run, stop or check the background server. | [`sessions.md`](sessions.md) |
| [`sprcode completion`](#sprcode-completion) | Print the shell code for Tab completion. | this file |

## Conventions

- Syntax: `[X]` is optional, `X...` may be repeated, `A | B` is one of them.
- Model references are written `PROVIDER/MODEL` as defined in the
  configuration (see [`config.md`](config.md), "Model references"). Only
  configured models are accepted.
- Standard output carries only the result of a command, so it can be piped.
  Progress, notices and errors go to standard error. Progress is shown only
  when standard error is a terminal.
- Commands that open the TUI need a terminal on standard input and output;
  otherwise they fail with exit code `2`.
- The workspace (`DIR`, `-C DIR`, or the current directory) must be a
  directory; it is used absolute and with links resolved, as the server
  keeps a session's (RFC 0026).
- Commands that use sessions (`attach`, `ls`, `kill`, `send`, `chat`, `new`) start
  the server if it is not running (see [`sessions.md`](sessions.md),
  "Server"). `models`, `commit` and `run` work without the server, and
  `sprcode server stop`, `sprcode server status`, `sprcode chat --list` and the
  script form of `sprcode chat` never start one.

- Options of `sprcode` itself (`--model`, `--name`, `--yes`, `-C`) and a task
  cannot be combined with a command: `sprcode --model m ls` is an error (exit
  `2`); options of a command come after its name. Global options are the
  exception.
- There is no `help` command; `sprcode help` runs the task "help". Help is
  `-h` / `--help`.

### Terminal output

Text that comes from outside `sprcode` (the model's answer, tool lines,
notices with file names, errors of a provider) may hold escape sequences:
OSC 52 writes the clipboard, `ESC [ 2K` and `\r` erase what is shown, OSC 8
plants a link. `sprcode run` and `sprcode chat` remove them before
writing (RFC 0035): escape sequences, control
characters other than newline and tab, and the bidirectional controls
U+202A–U+202E and U+2066–U+2069. `sprcode`'s own colours are added after
that. The final answer of `sprcode run` on standard output is cleaned the
same way; `--report=json` escapes them as JSON does.

Questions show such characters instead of removing them, so the user sees
that a command hides something: `␛` for `ESC`, `⟨U+202E⟩` for the others,
invisible characters too: U+200B–U+200F, U+FEFF, the soft hyphen U+00AD,
U+061C, U+180E, U+2028–U+2029, U+2060–U+2064 and the tag characters
U+E0000–U+E007F (RFC 0048) (`\e` and `<U+202E>` without Unicode), and a line `note: this question contains 2 hidden
characters, shown as ⟨…⟩`. The answer is built from the question as the
server sent it, so an "always" rule stays as proposed.

## Global options

Accepted by every command, before or after the command name.

| Option | Meaning |
|--------|---------|
| `-h`, `--help` | Show help for `sprcode` or the given command, exit `0`. |
| `-V`, `--version` | Show the version, exit `0`: `sprcode 0.2.0`, or `sprcode 0.2.0 (abc1234 2026-11-11)` with the commit and its date for a build of the pipelines (`SPRCODE_BUILD_COMMIT`, `SPRCODE_BUILD_DATE` at build time). |
| `--config FILE` | Use `FILE` instead of the user config file. **(assumption)** |

## Exit codes

The same for all commands, unless a command says otherwise.

| Code | Meaning |
|------|---------|
| `0`  | Success. |
| `1`  | The command ran but failed: task failed or cancelled, session not found, nothing to commit, model request failed, … |
| `2`  | Invalid arguments or configuration, or no terminal where one is needed. |
| `130` | Interrupted with `Ctrl-C` (one-shot commands only). |

## sprcode

```sh
sprcode [--model PROVIDER/MODEL] [--name NAME]
sprcode --continue [--model PROVIDER/MODEL]
```

Same as `sprcode new` in the current directory: creates a session and attaches
the TUI to it. This is the main way to use `sprcode` interactively.

`--continue` (`-c`) attaches to the last session of the current directory
instead (see [`sessions.md`](sessions.md), "The last session of a
workspace"), running or saved; a saved one is resumed. With `--model`, that
session's model is changed first, as `sprcode chat NAME --model` does;
`SPRCODE_MODEL` does not change it. Without such a session it creates one, as
`sprcode` without the option, after the note
`sprcode: no session in ~/ws/project yet; starting one` on standard error.
`--continue` with `--name` or with a task is an error (exit `2`). The steps
below apply, with "attach" in the place of "create" in step 4.

`sprcode` without a command and without a task always opens the TUI; with a
task (`sprcode TASK...`) it is one-shot mode (see [`sprcode run`](#sprcode-run)).

| Option | Meaning |
|--------|---------|
| `--model` | Model of the new session. Default: `SPRCODE_MODEL`, then `default_model`. |
| `--name` | Session name. Default: the workspace directory name, made unique. |
| `-c`, `--continue` | Attach to the last session of the current directory; without one, create one. |

`--yes`, `--no-ask` and `-C` belong to one-shot mode; without a task they
are an error (exit `2`).

Steps, in this order; each failure exits before the terminal is changed, so
its message is printed normally:

1. Load the configuration. No user file or an invalid one: the message of
   [`config.md`](config.md), "Validation", exit `2`.
2. Check that standard input and standard output are terminals. Otherwise
   exit `2` with `sprcode: the TUI needs a terminal; use "sprcode run TASK" or
   "sprcode chat"`.
3. Connect to the server, starting it if needed (see
   [`sessions.md`](sessions.md), "Server"). If it cannot start: exit `1`.
4. Create the session in the current directory. A taken `--name`: exit `1`;
   an invalid name or unknown `--model`: exit `2`. If other sessions work
   in the same workspace, the note of [`sprcode new`](#sprcode-new) is printed on
   standard error.
5. Open the TUI attached to the new session (see [`tui.md`](tui.md)).

The session is created even if the user leaves without sending a message;
it stays in `sprcode ls` like any other session. **(assumption)**

When the TUI exits, the terminal is restored first; then one line on
standard error says how to return, e.g.
`sprcode: detached from project; "sprcode attach project" to return`. **(assumption)**

| Exit | When |
|------|------|
| `0` | Detached (`Ctrl-D`, `Ctrl-C` twice, `/detach`, `/quit`), or the session ended (killed). |
| `1` | The server could not be started or the connection was lost for good; a taken name; `SIGTERM` or `SIGHUP` (the session keeps running). |
| `2` | Invalid options or configuration, no terminal, an invalid name, an unknown model. |

`SIGTERM` and `SIGHUP` restore the terminal and exit with `1`; the session
keeps running on the server.

## sprcode run

```sh
sprcode run [--model PROVIDER/MODEL] [--yes | --no-ask] [-C DIR] [--skill NAME]...
         [--agent NAME] [--report[=text|json]] [--keep-tmp] [TASK...]
sprcode TASK...
```

Runs one task without the TUI and exits when it is done.

- `sprcode TASK...` is a short form of `sprcode run TASK...`. It is used when the
  first argument is not a command name; `sprcode run` is needed for a task that
  starts with a command name (e.g. `sprcode run "commit the docs"`).
- `TASK...` words are joined with spaces. `-` reads the task from standard
  input, and so does no task when standard input is not a terminal (`echo
  "fix the build" | sprcode run`). No task on a terminal is a usage error:
  `sprcode: no task: give it as words or on standard input`. With words,
  standard input is not read. A task on standard input may have at most
  1 MiB (`the task is longer than 1 MiB`) and must be UTF-8; both are
  usage errors (RFC 0027).
- Runs in a temporary session that is not listed and ends with the task.
- Standard output: the model's final answer as plain text (Markdown
  source): the text of the last answer of the turn, written when the turn
  ends with `done`. Nothing is written to it when the turn fails, is
  cancelled or stops at its limit.
- Standard error: one line per tool call when it has finished, the text the
  model wrote before its tool calls, notices and errors:

  ```
  Let me look at the test first.
  ✓ read_file tests/parse.rs (lines 1–80) — 80 lines
  ✗ run_command cargo test parse — exit code 101
  ⊘ edit_file src/parse.rs (line 12) — denied: needs permission, and no one can answer
  sprcode: limit reached
  ```

  A tool line has the state (`✓` done, `✗` error, `⊘` denied or
  cancelled), the tool, its summary and a short result: the number of lines
  for `read_file`, `list_files` and `search_files`, the last line for
  `run_command`, else the first line; each cut to 120 characters. With
  `tui.symbols = "ascii"`, or `auto` and a locale that is not UTF-8, the
  marks are `+`, `x` and `-`. Notices and errors start with `sprcode: `.
  Tool lines and notices have no colour, and there is no summary line.
  **(assumption)**
- Questions: when standard input is a terminal and the task is not read
  from it (`-`), `sprcode run` asks like [`sprcode chat`](command-chat.md): the
  question on standard error, the answer as a line on standard input:
  `y`, `a` (then a proposal's number, `Enter` for the first, or a typed
  rule), `n`, `e` (then the message) or `c`; `y`, `n` or `c` for a limit
  question. A question from the model (`ask_user`, see
  [`tools-model.md`](tools-model.md), "ask_user") is asked one question after
  another, with numbered options (see [`command-chat.md`](command-chat.md), "Questions from the model").
  An answer the server does not accept is shown as
  `not accepted: …` and the question is asked again. The end of standard
  input counts as "no one can answer". New file content is shown up to 40
  lines, then `… N more lines`; `v` (the pager) is not offered here.
  **(assumption)** When standard error is a terminal and `NO_COLOR` is not
  set, questions are coloured as in `sprcode chat`: diffs, and with
  `tui.syntax_highlight` code highlighted with the `ansi` theme
  ([`command-chat.md`](command-chat.md), "Syntax highlighting", RFC 0060).
  Standard output does not change.
- Otherwise there is no one to ask: a tool call whose action is `ask` is
  denied and the model is told so, and a limit question stops the turn with
  "limit reached" on standard error and exit code `1`.
- `--yes` allows tool calls that would ask, without asking; `deny` rules and
  the workspace boundary still apply (see
  [`config-permissions.md`](config-permissions.md)). It does not answer limit questions.
- `--no-ask` never asks, even on a terminal: `ask` is denied as above.
- Language servers (see [`tools-lsp.md`](tools-lsp.md), "lsp"): the start question
  is asked like other questions, with `y`, `n`, `e` or `c`; `--yes` starts
  servers without asking. Where no one can answer, the `lsp` tool is left
  out unless `[lsp] start = "allow"`. The servers run in the `sprcode run`
  process and stop when the turn ends.

| Option | Meaning |
|--------|---------|
| `--model` | Model to use. Default: the agent's `model`, then `default_model`. |
| `--yes` | Allow tool calls that would ask; `deny` rules still apply. |
| `--no-ask` | Do not ask on the terminal; deny tool calls that would ask. |
| `-C DIR` | Workspace. Default: the current directory. |
| `--skill NAME` | Turn on skill `NAME` for the task; repeatable, in the order given (see [`skills.md`](skills.md)). Not in the short form `sprcode TASK...`. |
| `--agent NAME` | Run the task with agent `NAME` (see [`agents.md`](agents.md)). Default: `agents.default`; when that cannot be set, a notice on standard error, and `build` runs. A model `--model` names wins over the agent's. An agent that widens permissions says so on standard error. Not in the short form. |
| `--keep-tmp` | Keep the run's scratch directory (see [`sessions.md`](sessions.md), "Scratch directory") and print `sprcode: scratch directory kept: PATH` on standard error. Without it the directory is removed when the run ends, also after a failure or a signal. Not in the short form. |
| `--report` | Print a report instead of the last answer, as Markdown; `--report=json` prints it as one JSON object, `--report=text` is the same as `--report`. The value needs the `=`: in `sprcode run --report json`, `json` is a word of the task. Not in the short form. See [Reports](#reports). |

`--yes` and `--no-ask` cannot be combined (exit `2`).

| Exit | When |
|------|------|
| `0` | The turn ended with `done`. |
| `1` | The turn failed (provider error), stopped at its limit, or was cancelled with the `c` answer; or `SIGTERM` / `SIGHUP`. |
| `2` | Invalid options or configuration, an unknown `--model`, `--skill` or `--agent` (the message lists the found skills or agents), a `-C` that is not a directory, an empty task, no task on a terminal, a task on standard input longer than 1 MiB or not UTF-8, a `--report` value other than `text` or `json`. |
| `130` | `Ctrl-C`. |

`Ctrl-C`, `SIGTERM` and `SIGHUP` cancel the turn as in the TUI (see
[`agent-loop.md`](agent-loop.md), "Cancellation"): a running command is
stopped, then `sprcode run` exits. Further signals while it stops are
ignored, so no command is left running. **(assumption)**

### Reports

`sprcode run --report` (RFC 0027) works on the task as an issue and prints a
report: what the model handed in with the [`report`](tools-model.md#report)
tool, and what `sprcode` saw itself in the events of the run.

```sh
sprcode run --report "analyse this repository for security problems"
cat issue.md | sprcode run --report
sprcode run --report=json -C ~/ws/api < issue.md > report.json
```

- The task goes to the model inside a short fixed frame
  (`src/report/work.md`): look at the code with the tools, make and check
  changes when the task asks for them, decide yourself when a question is
  not answered, call `report` once at the end, as the last call. The task
  is between `<task>` and `</task>`.
- A valid `report` call ends the work turn with `done` once the calls of
  that answer have run: no request follows for a closing answer, which
  nobody would read.
- The model gets the `report` tool; without `--report` it does not.
- When the turn ends with `done` and the model gave no report, `sprcode run`
  sends one more message: `Call the report tool now with the result of
  your work on the task; use no other tools.` Without a report after that,
  the report has the status `unknown` and the last answer of the work turn
  as its summary, and `sprcode: the model gave no report; its status is
  unknown` goes to standard error.
- Questions are answered as without `--report`. With the default
  permissions, a run without a terminal and without `--yes` reads, lists
  and searches, but edits nothing and runs no command: the safe way for an
  audit.
- Standard error gets what it gets without `--report`. Standard output
  gets only the report.

What the report holds:

| Field | From | Meaning |
|-------|------|---------|
| `version` | `sprcode` | `1`. Fields may be added within a version; renaming or removing one needs a new version. |
| `workspace`, `model` | `sprcode` | Absolute workspace; `provider/model`. |
| `outcome` | `sprcode` | How the work turn ended: `done`, `limit` or `failed`. |
| `status` | model | `solved`, `partly_solved`, `not_solved`, or `unknown` without a report. |
| `summary` | model | What was done and the outcome. Without a report: the last answer, or the error of a failed run. |
| `findings` | model | `severity` (`critical`, `high`, `medium`, `low`, `info`), `title`, `file`, `line`, `detail`. |
| `follow_ups` | model | What is left to do. |
| `tasks` | model | The last task list of the run (see [`tools-model.md`](tools-model.md), "todo"): `text` and `state`; text heading "Tasks", as `- [x] Read`, `- [ ] Fix (active)`, `- [ ] Test`. |
| `changes` | `sprcode` | `edit_file`, `write_file`, `move_file` and `delete_file` calls that were done, in order: `path` and `kind` (`edited`, `written`, `moved`, `deleted`); a move has `from` too, and `path` is its new path; the text shows it as moved FROM → PATH. An edit or write of a path already listed as edited or written is not listed again. Files in the scratch directory are not changes. |
| `scratch` | `sprcode` | The same for files in the scratch directory (RFC 0029), with absolute paths; text heading "Scratch files". |
| `commands` | `sprcode` | `run_command` calls that ran: `command` and `exit_code` (`null` after a timeout or a signal). |
| `files_read` | `sprcode` | Paths of `read_file` calls that were done, each once, in order. |
| `tool_calls` | `sprcode` | Every tool call but `report`, in order: `tool`, `summary`, `state` (`done`, `error`, `denied`, `cancelled`) and `result`, as on the tool line. |
| `counts` | `sprcode` | The calls by state: `done`, `error`, `denied`, `cancelled`. |
| `usage` | `sprcode` | `input_tokens`, `output_tokens`, `cache_read_tokens`, `cache_write_tokens` and `requests` of all turns of the run. Input includes the input read from and written to the prompt cache, as the token counters do (see [`tui-status.md`](tui-status.md), "Token counters"); a provider charges those parts apart from the rest. The text header shows them as `45.1k (cached 40.2k, written 4.9k) in`, each only when it is not zero. |
| `secrets_hidden` | `sprcode` | Secrets hidden from the model in the task and the tool results (see [`agent-loop.md`](agent-loop.md), "Secrets"); the text says `2 secrets were hidden from the model.` when there are any. |
| `duration` | `sprcode` | Seconds. |

Paths are relative to the workspace when inside it.

**JSON** (`--report=json`): one object with these fields, indented, then
a newline.

**Text** (`--report`): Markdown, without colour. Empty sections are left
out:

```markdown
# Partly solved

~/ws/rust/sprcode · anthropic/sonnet · 3 min · 45.1k in, 3.2k out

Found two problems; fixed the path check, the other needs a decision.

## Findings

- **high** Path check follows links — `src/tools/paths.rs:41`
  A link inside the workspace can point outside it; resolve it first.

## Changes

- edited `src/tools/paths.rs`

## Follow-ups

- Decide whether extra_dirs may hold links.

## Tool calls

- ✓ read_file src/tools/paths.rs (lines 1–120) — 120 lines
- ✓ edit_file src/tools/paths.rs (line 41) — 1 change
```

After a limit the line `The run stopped at its limit.` follows the
second line, after a failed run `The run failed.`. With `tui.symbols =
"ascii"`, or `auto` and a locale that is not UTF-8, the marks are those of
the tool lines and `·` and `—` are `-`.

| The work turn | Standard output | Exit |
|---------------|-----------------|------|
| `done` | the report | `0`, whatever the `status` |
| `limit` | the report, `outcome` `limit` | `1` |
| `failed` | the report, `outcome` `failed`, status `unknown` | `1` |
| cancelled (`c`, `Ctrl-C`, a signal) | nothing | `1`, `130` after `Ctrl-C` |

## sprcode new

```sh
sprcode new [-d] [--name NAME] [--model PROVIDER/MODEL] [--skill NAME]... [--agent NAME] [DIR]
```

Creates a session with workspace `DIR` (default: the current directory) and
attaches the TUI to it. Without `-d` it follows the steps, messages and exit
codes of [`sprcode`](#sprcode), with `DIR` as the workspace.

| Option | Meaning |
|--------|---------|
| `-d`, `--detach` | Do not attach; print the session name on standard output. |
| `--name` | Session name. Default: the workspace directory name, made unique. |
| `--model` | Model of the session. Default: `SPRCODE_MODEL`, then the agent's `model`, then `default_model`. A model given this way wins over the agent's. |
| `--skill NAME` | Turn on skill `NAME` in the session; repeatable (see [`skills.md`](skills.md)). |
| `--agent NAME` | The agent of the session (see [`agents.md`](agents.md)). Default: `agents.default`. |

Fails with `1` if the name is taken, and with `2` for an invalid name, an
unknown model, an unknown skill or agent (no session is created; the
message lists the names found) or a `DIR` that is not a directory. If other sessions work in
the same workspace, a note on standard error names them.

## sprcode attach

```sh
sprcode attach [NAME]
```

Attaches the TUI to session `NAME`. Without `NAME`: attaches directly if
exactly one session exists, and fails with `1` (`no sessions`) if there are
none. With several, the TUI opens on the session list, over the first session
of the list; `Esc` there exits `0` with the detach line of that session.

An unknown `NAME` fails with `1`. Configuration and terminal are checked as
for [`sprcode`](#sprcode), before anything else.

## sprcode ls

```sh
sprcode ls [--json] [--label LABEL]
```

Lists the sessions, running and saved, one per line: name, workspace, git
state, provider/model, agent, state (`idle`, `working`, `waiting`, or `saved` for a
session on disk that is not loaded), age. A session whose conversation was
shortened then says so (`shortened 2× (182 messages not sent)`, RFC 0062).
A waiting session ends with `? ` and the question's summary. No sessions:
prints nothing, exit `0`.

```
sprcode  ~/ws/rust/sprcode  main ↑2   anthropic/sonnet  build    waiting  12m  ? run_command: cargo test parse
docs       ~/ws/docs            draft     local/qwen        analyst  idle     2h
old        ~/ws/old                       local/qwen        build    saved    3d
```

The git column (RFC 0050) is as in the session row ([`tui.md`](tui.md), "Git
in the session row"): the branch or `@a1b2c3d`, with `↑2 ↓1` and
`(rebase)` when they apply (`^2 v1` with ASCII symbols, `tui.symbols`), the
name cleaned and cut to 32 cells. It is empty for a saved session, a
workspace outside a repository and with `[tui] git = false`; when no
session has git state, the column is left out.

| Option | Meaning |
|--------|---------|
| `--label LABEL` | Only the sessions with this label (RFC 0055; a program gives them when it creates a session, see [`protocol.md`](protocol.md), "Bridges"). |
| `--json` | Print a JSON array instead of the table: per session `name`, `workspace` (absolute), `model`, `agent`, `labels`, `state`, `created` (seconds since 1970), `queued` (messages waiting for the turn), `question` (`id`, `kind`, `summary`, or `null`), `input_tokens`, `output_tokens` and `cache_read_tokens` (used so far, see [`tui-status.md`](tui-status.md), "Token counters"), `tmp`, the scratch directory (see [`sessions.md`](sessions.md), "Scratch directory"), or `null` when it does not exist, and `git` (RFC 0050): `branch`, `detached`, `ahead`, `behind` (`null` without an upstream), `operation` (`merge`, `rebase`, `cherry-pick`, `revert`, `bisect`, or `null`), or `null` without git state. |

## sprcode kill

```sh
sprcode kill NAME...
sprcode kill --all
```

Ends the named sessions and deletes their saved files and scratch
directories; a running turn is
cancelled first. Saved sessions are deleted without resuming them. Unknown
names are reported on standard error and give exit `1`; the known ones are
still ended.

## sprcode export

```sh
sprcode export NAME FILE
```

Writes session `NAME`, running or saved, to `FILE` as one JSON file with
mode `0600` (replaced if it exists): its settings, history and event log,
as saved (see [`sessions.md`](sessions.md), "Persistence"). The session goes
on. Exit `1` if there is no such session or the file cannot be written.

## sprcode import

```sh
sprcode import FILE [--name NAME]
```

Adds the session in `FILE`, written by `sprcode export`, as a saved session
and prints its name: `--name`, or the name in the file made unique (`-2`,
…). It is resumed by the first command that names it. Exit `1` if the
file cannot be read, is of a newer format, or `--name` is taken; `2` for
an invalid name.

Session rules in the file are not imported (RFC 0035); each one is named
on standard error: `sprcode: left out the session rule allow
run_command(cargo test) (rules are not imported)`. They can be granted
again with "always". Active skills and queued messages are not imported
either (RFC 0048): `sprcode: left out the skill pdf (skills are not
imported)`, and `sprcode: left out 2 queued messages (queued messages are
not imported)` (`1 queued message` for one). The skills can be turned on
again, the messages sent again.

## sprcode send

```sh
sprcode send NAME MESSAGE...
sprcode send --continue MESSAGE...
```

Sends `MESSAGE` to session `NAME` as if typed in the TUI and returns at once;
it does not wait for the answer. `-` reads the message from standard input.
If a turn is running, the message is queued. An empty message exits `2`, an
unknown session `1`.

`--continue` (`-c`) sends to the last session of the current directory (see
[`sessions.md`](sessions.md), "The last session of a workspace"); all words
are then the message. A saved session is resumed. Without such a session it
fails with `1` (`sprcode: no session in ~/ws/project`) and creates none: a
message for an empty new session is more likely a mistake of a script.

## sprcode chat

Talks to sessions in the terminal with lines of text, without the TUI, or
answers their questions: see [`command-chat.md`](command-chat.md).

## sprcode models

```sh
sprcode models [--json | --set-default PROVIDER/MODEL]
```

Lists all configured providers and models, one model per line, in config
order: `PROVIDER/MODEL`, model id, context window (rounded down, `32k`,
`1M`), and the marks `default` for `default_model` (`default (SPRCODE_MODEL)` or
`default (project)` when one of those sets it) and `no key` for a
provider whose `api_key_env` variable is not set. `api_key_cmd` is not run,
so such providers are never marked. An image model (`kind = "image"`,
RFC 0047) has `-` for its context and the mark `image`. Fails with `2` if
the configuration is invalid.

```
anthropic/sonnet  claude-sonnet-5-5  200k  default, no key
local/qwen        qwen3-coder:30b     32k
local/draw        flux                  -  image
```

`--json` prints an array of objects with `model`, `provider`, `name`, `id`,
`kind` (`chat` or `image`), `context_window` (`null` for an image model),
`max_output_tokens` (or `null`), `default`, `default_from`
(`user`, `project` or `env` for the default model, `null` for the others) and
`key` (`config`, `env`, `missing`, `command` or `none`). **(assumption)**

`--set-default MODEL` saves `MODEL` (also the short form; a chat model) as `default_model`
in the user file, as `config.md`, "Writing the user file", says, and prints
`default model: local/qwen (saved in ~/.config/sprcode/config.toml)`. When
`SPRCODE_MODEL` or the project file of the current directory still sets another
default, a note on standard error says so. An unknown model fails with `2`
and lists the models; the file is not changed. It needs no server.

| Option | Meaning |
|--------|---------|
| `--json` | Print a JSON array instead of the table. **(assumption)** |
| `--set-default MODEL` | Save `MODEL` as `default_model` in the user file. |

## sprcode skills

```sh
sprcode skills [--json]
```

Lists the skills the current directory would find as a workspace, with the
user file and the project file of that directory, in order of priority (see
[`skills.md`](skills.md)): name, source (`config`, `project`, `user`),
directory, and the description, or `shadowed by DIR` for a skill another one
of the same name wins over. Paths in the workspace are relative to it, those
in the home directory start with `~/`. Each skipped file and missing
configured directory is a `sprcode: warning: …` line on standard error. With no
skills, it prints the directories searched. It needs no server. Exit `0`;
`2` if the configuration is invalid.

```
release-check  config   ~/team/release-check  Steps before a release.
pdf            user     ~/.claude/skills/pdf  Read PDF files.
pdf            project  .agents/skills/pdf    shadowed by ~/.claude/skills/pdf
```

`--json` prints an object: `skills` (each with `name`, `description`,
`dir`, `source`, `shadowed_by` or `null`), `dirs` (each with `path` and
`source`) and `warnings`, with absolute paths.

## sprcode agents

```sh
sprcode agents [-C DIR] [--json]
```

Lists the agents that workspace `DIR` (default: the current directory)
would find, with the user file and the project file of that directory, in
order of priority (see [`agents.md`](agents.md), "Where agents are
found"). They are grouped by the directory they were found in, with its
source, `built-in` for the built-in agents. Each line has the name, the
mode, the model, and the description or `shadowed by FILE`; then, after
`; `, `subagents are not supported yet`, `hidden`, `replaces the built-in
agent` and `widens permissions` where they apply. Paths in the workspace
are relative to it, those in the home directory start with `~/`. Each
warning (a skipped file, a key left out) is a `sprcode: warning: …` line
on standard error. With no agents at all, it prints the directories
searched. Text from agent files is cleaned of escape sequences. It needs no
server. Exit `0`; `2` if the configuration is invalid or `DIR` is not a
directory.

```
~/.config/opencode/agents (user)
  analyst    primary  anthropic/sonnet  Reconstructs and explains legacy C/C++ systems
built-in
  build      primary                    The default: reads, edits and runs commands behind your permission rules.
  plan       primary                    Reads and plans without changing files.
.opencode/agents (project)
  architect  primary                    Designs modules; hidden
```

`--json` prints the object of the protocol's `agents` answer: `agents`
(each with `name`, `description`, `mode`, `source`, `file`, `model`,
`tools` left out, `rules`, `hidden`, `widens`, `replaces_builtin`,
`shadowed_by`, `color`; fields that are empty or `false` are left out),
`dirs` and `warnings`, with absolute paths, except `shadowed_by`, which is
as the list shows it.

## sprcode mcp

```sh
sprcode mcp [--json]       # the MCP servers and their processes
sprcode mcp restart NAME   # stop all processes of NAME and start them again
sprcode mcp stop NAME      # stop them; they start when a session needs them
sprcode mcp add NAME [-e|--env KEY=VALUE]... [--timeout SECS] [--start first-use|session] -- PROGRAM [ARGS...]
sprcode mcp remove NAME    # also: sprcode mcp rm NAME
```

Lists the MCP servers of the user file (RFC 0057, see
[`tools-mcp.md`](tools-mcp.md), "Status"), from the `mcp_status` request:
a head row, then one row per process, a server without a process with `-`
as its workspace: name, workspace (`~/…` in the home directory), state
(`failed: <reason>`), the number of tools offered and the sessions that
used it. Under a row, indented, the tools left out (`left out NAME:
REASON`) and the last 5 lines of standard error (`| LINE`). Text from the
MCP server is printed without escape sequences. Without servers it prints
`no MCP servers in [mcp] of the user file`. Listing starts the sprcode
server, as `sprcode ls` does.

```
NAME  WORKSPACE  STATE                      TOOLS  SESSIONS
ri3   ~/ws/a     ready                          2  s, t
    left out bad name: the name is not 1 to 64 characters of A-Z, a-z, 0-9, `_` and `-`
    | listening on stdio
web   -          failed: exited: no config      0
```

`--json` prints an array, one object per process: `name`, `workspace`
(absolute, or `null`), `state`, `reason`, `sessions`, `tools`, `left_out`
(each with `name` and `reason`) and all kept lines of `stderr`.

`restart` and `stop` act on all processes of the server and then print the
list. They need a running sprcode server and fail with `1` without one; a
name not in `[mcp]`, and `restart` of a server that has no process, fail
with `2`. `restart` prints why each process that did not start again
failed, on standard error, and exits `1`.

`add` and `remove` (RFC 0061) write the user file (`--config FILE` if
given) and do not talk to the sprcode server: its reload of the user file
starts or stops the server's processes (see [`tools-mcp.md`](tools-mcp.md),
"Servers"). They write as [`config.md`](config.md), "Writing the user
file", says.

- `add` writes `[mcp.servers.NAME]` after the other servers, or at the end
  of the file; `[mcp]` and `[mcp.servers]` are not written as headers.
  Everything after `--` is the command, so `add ri3 -- ri3-mcp --stdio`
  passes `--stdio` to `ri3-mcp`. `--env` can be repeated, and a later key
  replaces an earlier one; `env`, `timeout` and `start` are written only
  when given. Without a user file, `add` creates it, mode `0600`, with only
  the new table.
- `remove` deletes the table, and `[mcp.servers]` and `[mcp]` when they
  become empty and were not written as headers.
- Each prints one line: `added NAME to ~/.config/sprcode/config.toml`
  (with ` (a new file)` when it created it), `removed NAME from …`.
- Nothing is written, and they exit `2`, when the name is not valid, the
  program is empty, an `--env` is not `KEY=VALUE` with a key, the timeout
  is outside 1–600, `--json` is given, `add` names a server that is
  already there (remove it first), `remove` names one that is not, or the
  new text does not load.
- They refuse, with `2`, when `SPRCODE_TMP` is set: `not from a command of
  a session; run it in your own shell` (see [`security.md`](security.md)).

## sprcode permissions

```sh
sprcode permissions [DIR] [--json]          # saved rules that hold in DIR (default: .)
sprcode permissions --all [--json]          # every saved rule, of every workspace
sprcode permissions remove RULE [DIR]       # also: rm; the rule saved for DIR
sprcode permissions remove RULE --everywhere  # the rule saved for every workspace
```

Lists and removes the saved "always" answers (RFC 0064; see
[`config-permissions.md`](config-permissions.md), "Saved rules"). It reads and writes
`permissions.toml` next to the user file (`--config FILE` if given) and
does not talk to the sprcode server; running sessions see a change at
their next tool call. `DIR` is resolved as a session's workspace; a `DIR`
that no longer exists is taken as written, so that its rules can still be
removed.

The list has a head row, then one row per rule: the rule, its scope
(`workspace` or `everywhere`) and the date it was saved; with `--all` also
the workspace (`~/…` in the home directory, `-` for every workspace, and
` (gone)` after one that no longer exists). An entry without `allow` is
shown as `(no allow: left out)`. Rules are shown with hidden characters
made visible (`<U+202E>`). Without rules it prints `no saved rules for
DIR` on standard error and exits `0`.

```
RULE                     SCOPE       ADDED       WORKSPACE
run_command(cargo test)  workspace   2026-12-19  ~/ws/rust/sprcode
fetch_url(docs.rs)       everywhere  2026-12-20  -
run_command(make)        workspace   2026-11-02  ~/ws/old (gone)
```

`--json` prints an array, one object per rule: `rule`, `scope`,
`workspace` (absolute, or `null`), `added` and `exists`.

`remove` names the rule as listed (`allow ` before it is taken too) and
prints `removed allow RULE for DIR` or `… for every workspace`. A rule not
saved for that scope exits `2`; a file that cannot be read exits `1` and
is not written. There is no `add`: a model that follows a README's line
could call it. `remove` only makes permissions stricter, so a command of a
session may call it.

## sprcode commit

```sh
sprcode commit [-a] [--model PROVIDER/MODEL] [--hint TEXT] [DIR]
```

Prints a generated commit message for the changes staged in the git
repository that holds `DIR` (default: the current directory) on standard
output. Commits nothing. Only staged changes are described, all of them,
also those outside `DIR`; with `-a`, also the unstaged changes of tracked
files, as `git commit -a` commits them. The project's commit rules come from its agent file
(`AGENTS.md`, `AGENT.md` or `agent.md` at the repository root). How changes
are collected and the message is generated: [`commit.md`](commit.md).

| Option | Meaning |
|--------|---------|
| `-a`, `--all` | Describe all changes of tracked files, staged or not, as `git commit -a` commits them. Untracked files are left out. |
| `--model` | Model to use. Default: `commit.model`, then `default_model`. |
| `--hint TEXT` | Extra instruction for the model, e.g. `--hint "fixes #12"`. |

Standard output gets only the message, ending with one newline. Standard
error shows a progress line when it is a terminal. Exit `1` if nothing is
staged (with `-a`: nothing changed), `DIR` is not in a git repository, a merge, rebase, cherry-pick or
revert is in progress, or the model request failed; `130` after `Ctrl-C`.
All errors: [`commit.md`](commit.md), "Errors".

```sh
git add -A && sprcode commit | git commit -F -
git add src && sprcode commit --hint "fixes #12" | git commit -F -
sprcode commit -a | git commit -a -F -
```

## sprcode server

```sh
sprcode server             # run the server in the foreground
sprcode server stop        # stop the running server; its sessions stay saved
sprcode server status      # print whether a server runs, its PID and session count
sprcode server start       # start it in the background unless one runs
sprcode server socket      # print the path of its socket
```

`sprcode server` fails with `1` if a server is already running, and with `2`
if the configuration is invalid. `stop` keeps every session saved; it asks
for confirmation on a terminal when sessions are working or waiting for an
answer (their turns are interrupted); `--force` skips it. It waits until
the server has stopped its sessions, and fails with `1` if no server runs.

`status` prints `running, pid 4242, 3 sessions (2 running, 1 busy), version
0.1.0` and exits `0`, or prints `not running` and exits `1`. Busy sessions
are working or waiting for an answer.

`start` (RFC 0055, for programs) starts the server in the background unless
one runs, waits until it answers `hello`, and exits `0`; a running server
of another version counts, as a program speaks the bridge contract (see
[`protocol.md`](protocol.md), "Bridges"). It prints nothing. It fails with
`2` for an invalid configuration and with `1` when the server does not
answer within 10 s, as every start waits. `socket` prints the path of the
socket (whether a server runs or not) and exits `0`.

## sprcode completion

```sh
sprcode completion [bash | zsh | fish | elvish | powershell]
```

Prints the shell code that turns on Tab completion for `sprcode`. Without a
shell name, the shell is taken from the file name in `$SHELL`; if that is not
one of the shells above, the command fails with `2`.

Install it by loading the code on every shell start, so it always matches
the installed `sprcode`:

```sh
echo 'source <(sprcode completion bash)' >> ~/.bashrc
echo 'source <(sprcode completion zsh)'  >> ~/.zshrc
echo 'sprcode completion fish | source'  >> ~/.config/fish/config.fish
```

The code does not contain a fixed list. On every Tab the shell runs
`COMPLETE=<shell> sprcode -- <words>`, and `sprcode` prints the candidates and
exits before doing anything else. So completion knows:

- commands, options and fixed values (e.g. shell names);
- `--model`: every configured `PROVIDER/MODEL`, with its model id. It reads
  the default user and project files; a `--config` on the same command line
  is not used. If the configuration cannot be loaded, there are no
  candidates and no error. **(assumption)**
- files for `--config`, directories for `-C` and `DIR`;
- session names for `attach`, `kill`, `send` and `chat`, described by
  their workspace. They come from a running server; completion never starts
  one and gives up after 1 s.

`COMPLETE` empty or `0` is the same as not set.

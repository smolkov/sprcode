# Tasks and sessions

## Commands

| Command | Purpose |
|---------|---------|
| `sprcode` | New session in the current directory, with the TUI; `sprcode -c` continues the last one there. |
| `sprcode TASK...`, `sprcode run TASK...` | Run one task without the TUI and exit. |
| `sprcode new`, `sprcode attach`, `sprcode ls`, `sprcode kill`, `sprcode send` | Manage sessions in the background server. |
| `sprcode chat` | Chat with a session in the terminal, or answer its questions. |
| `sprcode models` | List configured providers and models. |
| `sprcode skills` | List the skills found for the current directory. |
| `sprcode agents` | List the agents found for the current directory (`-C DIR` for another). |
| `sprcode mcp` | List the MCP servers of the user file (`--json`); `mcp restart NAME`, `mcp stop NAME`; `mcp add NAME -- PROGRAM [ARGS...]`, `mcp remove NAME`. |
| `sprcode permissions` | List the [saved answers](security.md#saved-answers) of this directory (`--all`: every one, `--json`); `permissions remove RULE [--everywhere]`. |
| `sprcode commit` | Print a commit message for the staged changes (`-a`: all changes of tracked files): `sprcode commit -a \| git commit -a -F -`. |
| `sprcode export`, `sprcode import` | Write a session to a file, add one from a file. |
| `sprcode server` | Run, start, stop or check the background server; `server socket` prints its socket. |
| `sprcode completion [SHELL]` | Print the shell code for Tab completion. |

All options and exit codes: [`spec/command.md`](../spec/command.md), and for `sprcode chat` [`spec/command-chat.md`](../spec/command-chat.md).

## Running a task

```sh
sprcode fix the failing test in tests/parse.rs
sprcode run --model local/qwen "explain src/main.rs"
sprcode - < task.txt                               # task from standard input
sprcode --yes -C ~/ws/app "run the tests and fix what fails"
```

The final answer goes to standard output, one line per tool call to
standard error. When `sprcode` runs in a terminal it asks before writing files
or running commands that the rules do not allow; in scripts such calls are
denied unless `--yes` is given. `deny` rules always apply. Exit codes: `0`
done, `1` failed or stopped, `2` usage or configuration error, `130`
`Ctrl-C`.

### Reports

`--report` prints a report instead of the answer: the status, findings
with a severity and a place, the changed files, the commands and every
tool call. `--report=json` prints it as JSON for scripts. Without words
the task comes from a pipe:

```sh
sprcode run --report "analyse this repository for security problems"
cat issue.md | sprcode run --report=json > report.json
```

## Background sessions

Sessions run in a background server, one per user. The first session command
starts it, and it exits after 60 s without sessions and clients. A session
keeps working while no one watches it, and waits only when it needs a
decision: a permission or limit question, or a question from the model.

```sh
# start and open
sprcode new -d --name api ~/ws/api       # start a session, print its name
sprcode new -d --agent plan              # a session with an agent
sprcode attach api                       # open it in the TUI
sprcode -c                               # go on with this directory's last session

# send work without attaching
sprcode send api "run the tests and fix what fails"
sprcode send -c "and the docs too"       # to this directory's last session

# look and clean up
sprcode ls                               # name, workspace, model, agent, state, age
sprcode ls --label ri3                   # sessions a program created with a label
sprcode kill api                         # end it and delete its saved files

# move a session to another machine
sprcode export api api.json              # write a session to one file
sprcode import api.json                  # add it again

# the server itself
sprcode server status                    # running, pid, sessions
sprcode server start                     # start it unless it runs (for scripts)
sprcode server stop                      # stop the server; sessions stay saved
```

Tab completion knows session names.

### Saving and resuming

Sessions are saved as they go, in `~/.local/state/sprcode/sessions/`
(`$XDG_STATE_HOME`), so they survive a server stop, a crash or a reboot.

- `sprcode ls` shows them as `saved`. `sprcode chat NAME` (or `send`) resumes
  one with its whole conversation and the rules you allowed.
- A turn that was running is interrupted, not continued.
- If its model is gone from the configuration, resume with
  `sprcode chat NAME --model PROVIDER/MODEL`.
- The files hold the conversation, including file contents and command
  output, so they are readable only by you. API keys are never saved.

The server reloads `config.toml` when it changes; new sessions use the new
file. Its socket is `$XDG_RUNTIME_DIR/sprcode/server.sock` (or
`/tmp/sprcode-$UID/server.sock`), in a directory only you can read.

## Chat in the terminal

`sprcode chat` is a plain-text chat: lines you type go to the model, its text
streams back with one line per tool call.

```sh
sprcode chat                             # new session here
sprcode chat api                         # chat with a running session
sprcode chat --questions                 # only answer questions, of all sessions
sprcode chat --list                      # open questions, one per line
sprcode chat api allow --id q3           # answer from a script
```

`Ctrl-C` cancels the running turn, `Ctrl-D` detaches (the session keeps
working), and `/help` lists the commands: `/cancel`, `/model`, `/usage`,
`/status [NAME]`, `/stats [RANGE]`, `/sessions`, `/attach NAME`,
`/new [NAME] [PROVIDER/MODEL]`, `/models`, `/skills [NAME]`, `/agent [NAME]`,
`/agents running`, `/detach`, `/kill`.

It shows each question with the diff or command and reads the answer as a
line:

| Question | Answers |
|----------|---------|
| Permission | `y` allow, `a` always (then a rule and how long it holds), `n` deny, `e` deny with a message, `c` cancel the turn. |
| Limit | `y` continue, `n` stop. |
| From the model | An option's number (`1,3: text` for several, with a text), your own text, `s` skip or `c` cancel. |

## Questions from the model

When a choice is yours (which design, which database), the model can ask with
the `ask_user` tool: one to four questions with options. You answer in the TUI
in the place of the input (what you typed is kept), or as numbered lines in
`sprcode chat` and `sprcode run`. You can always type your own answer instead.
The turn goes on with the answer.

`ask_user = "deny"` in `[permissions]` turns it off.

## Task list

On work with several steps the model keeps a task list with the `todo` tool.
The TUI shows it above the activity line while the turn runs, and as
`Tasks 3/5 done` after it and in later turns, until the model updates it. Your
next message then also reminds the model of the open items.

`sprcode chat` shows a line for each change, and `sprcode run --report`
includes the last list. `todo = "deny"` in `[permissions]` turns it off.

## Background commands

The model can start a command in the background (`run_command` with
`background`), such as a development server, and read its output later with
`command_output`. At most 4 run at once. They end with the session or the
server, not with the turn.

While one runs, the status row shows `▶ 1 background`: click it, or type
`/background`, to see the commands and what they print. There `Enter` shows
all the output and `s` stops one. The status box (`/status`) lists them too,
and a digit stops one.

## Undo

`/undo` goes back one turn, `/undo 3` three: the conversation, and the files
that the model changed, with its file tools or with commands (`sed -i`,
`cargo fmt`, a script). It first shows what it would put back, delete and move, and warns about files that were changed since. `Enter`
does it, and your message is back in the input to change and send again.

- For commands, undo needs `git` 2.29 or later; your own `.git` is never
  touched. It covers the files of the workspace that are not ignored, up to
  50 000. Other effects stay: a commit, an installed package, a file
  elsewhere, and what background commands did.
- An edit you make while a command runs counts as the command's. The plan
  lists every file, so look before you press `Enter`.
- After a command that switched the branch (`git checkout`, `git pull`), its
  files stay as they are; the plan says so. The same goes for a file that
  may be older than the command, such as one it moved into the workspace.
- The last 20 turns can be undone, for 30 days, with files of at most 8 MiB.
- There is no redo, and undo replaces neither Git commits nor backups.

For it, `sprcode` keeps copies of changed files as they were, and for
commands a copy of the whole workspace without ignored files (at most 1 GiB),
secrets included, in its state directory, readable only by you; they go with
the session. Files the model may not read, such as `.env`, are not in the
copy of the workspace. To undo only what the file tools changed, and keep no
such copy (the conversation then no longer shows what a command changed):

```toml
[session]
undo_commands = false
```

## Long conversations

When a conversation nears the model's context window, `sprcode` asks the
model for a summary of the work so far and sends that from then on in place
of the earlier messages, together with your own messages word for word, the
files changed, the task list and the background commands that still run.
It happens by itself at 80 % of the window, once more when the provider
says a request is too long, and when you type `/compact` (with a hint, what
the summary should keep: `/compact keep the plan for the parser`).

- The conversation shows `── conversation shortened: 161k → 24k tokens ──`;
  select it and press `o` to read the summary. The context in the status
  row has a `~` until the next request.
- The session list marks a shortened session with `✂`, the status box
  says `shortened 2× · 182 messages not sent`, and `sprcode ls` and
  `sprcode chat` say so too.
- Nothing is deleted: the conversation on the screen, the saved session
  and export keep every message. `/undo` to a turn before the shortening
  takes it back.
- The summary is written by the model and may miss details; the model is
  told to read files again before it edits them.

```toml
[history]
compact    = true   # false: only /compact shortens
compact_at = 80     # percent of the window, 50–95
```

User file only. Details: [`spec/context.md`](../spec/context.md), "History
size".

## Scratch directory

Each session gets a private directory for temporary files, outside the
workspace: `$XDG_RUNTIME_DIR/sprcode/sessions/<session>/tmp` (else
`/tmp/sprcode-$UID/…`), mode `0700`. The model may read and write there
without asking, so notes, test inputs and scripts to try something stay
out of your repository. Commands get it as `TMPDIR` and `SPRCODE_TMP`,
and `> $TMPDIR/out.txt` does not ask. Secret files stay denied there too.
It is made at the first turn and deleted with the session (`sprcode
kill`); `sprcode run` deletes it at the end unless `--keep-tmp` is
given. The status view shows it as `scratch`. To turn it off:

```toml
[session]
scratch = false
```

Details: [`spec/sessions.md`](../spec/sessions.md). To drive sessions from your
own program, see [Writing a client](clients.md).

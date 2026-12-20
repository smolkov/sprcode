# sprcode

`sprcode` is an AI coding agent for the terminal, written in Rust. You describe
a task in plain language; `sprcode` sends it to a large language model, runs the
tool calls the model asks for (read and edit files, run commands, ask a
language server) behind permission rules, and shows every change and command.

> Status: in development. The TUI (`sprcode`, `sprcode new`, `sprcode attach`), `sprcode run`
> (one task, without the TUI), sessions in the background server, saved and
> resumed (`ls`, `send`, `chat`, `kill`, `export`, `import`, `server`),
> `sprcode models`, `sprcode skills`, `sprcode agents`, `sprcode commit` and `sprcode completion` work. The TUI `/commit`
> dialog and context management come next. See [`todo.md`](todo.md).

## Install

Each [release](https://github.com/smolkov/sprcode/releases) has static
binaries for Linux and binaries for macOS, both for x86_64 and aarch64. For
example, on Linux x86_64:

```sh
version=1.2.1
name=sprcode-$version-x86_64-unknown-linux-musl   # macOS: aarch64-apple-darwin
url=https://github.com/smolkov/sprcode/releases/download/v$version
curl -fLO "$url/$name.tar.gz" -O "$url/SHA256SUMS"
sha256sum -c --ignore-missing SHA256SUMS          # macOS: shasum -a 256 -c --ignore-missing
tar xf "$name.tar.gz"
install -d ~/.local/bin && install "$name/sprcode" ~/.local/bin/
```

On Debian and Ubuntu, download the `.deb` of the release (`amd64` or
`arm64`); it brings the shell completions:

```sh
curl -fLO https://github.com/smolkov/sprcode/releases/download/v1.2.1/sprcode_1.2.1-1_amd64.deb
sudo apt install ./sprcode_1.2.1-1_amd64.deb
```

From crates.io, built from source (needs Rust and a C compiler):

```sh
cargo install sprcode --locked
```

The checksums show that a download is complete; that the pipeline of this
repository built it shows its provenance, with a current `gh`:

```sh
gh attestation verify sprcode_1.2.1-1_amd64.deb --repo smolkov/sprcode
```

## Build

The toolchain is pinned in `rust-toolchain.toml`; `rustup` installs it on
the first build.

```sh
cargo build --release
./target/release/sprcode --help
```

`ci/` holds the scripts the GitHub and GitLab pipelines run; they run
locally too:

| Script | Does |
|--------|------|
| `ci/check.sh` | `cargo fmt --check`, `clippy -D warnings`, and `ci/workflows.sh`. |
| `ci/workflows.sh` | The pipeline files keep their hardening: actions pinned by commit, checkouts without the token, secrets only on steps, `cargo publish --no-verify`, no cache in GitLab jobs with artifacts; every GitHub job has a GitLab job (`publish` excepted). |
| `ci/settings.sh` | Checks the GitHub settings that guard a release, read-only (needs `gh`); see [Release](#release). |
| `ci/live.sh build`, `ci/live.sh run` | The live tests against real APIs: built without the keys, run without cargo. |
| `ci/test.sh` | `cargo test`, and the tests of the scripts. |
| `ci/crate.sh [--allow-dirty]` | Packs the crate as crates.io gets it; builds and tests it. |
| `ci/build.sh TARGET` | Release build; Linux targets are musl and checked static. Needs `musl-tools`, or `cargo-zigbuild` for another architecture. |
| `ci/licenses.sh TARGET FILE` | The licence texts of everything linked into the binary, with `cargo-about`; `package.sh` and `deb.sh` ship them. |
| `ci/package.sh TARGET` | `dist/sprcode-VERSION-TARGET.tar.gz`. |
| `ci/deb.sh TARGET` | `dist/sprcode_VERSION-1_ARCH.deb` with `cargo-deb`; `lintian` if installed. |
| `ci/deb-test.sh DEB` | Installs, checks and removes the package; only in a throw-away container. |

## Shell completion

```sh
echo 'source <(sprcode completion bash)' >> ~/.bashrc   # bash
echo 'source <(sprcode completion zsh)'  >> ~/.zshrc    # zsh
echo 'sprcode completion fish | source'  >> ~/.config/fish/config.fish
```

Tab then completes commands, options, and the configured models for
`--model`. `elvish` and `powershell` work too; see
[`spec/command.md`](spec/command.md), "sprcode completion".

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
| `sprcode commit` | Print a commit message for the staged changes (`-a`: all changes of tracked files): `sprcode commit -a \| git commit -a -F -`. |
| `sprcode export`, `sprcode import` | Write a session to a file, add one from a file. |
| `sprcode server` | Run, start, stop or check the background server; `server socket` prints its socket. |
| `sprcode completion [SHELL]` | Print the shell code for Tab completion. |

All options and exit codes: [`spec/command.md`](spec/command.md), and for `sprcode chat` [`spec/command-chat.md`](spec/command-chat.md).

## The TUI

`sprcode` creates a session in the current directory and opens the full-screen
interface; `sprcode new [DIR]` does the same for `DIR`, and `sprcode attach NAME`
returns to a session (without a name and with several sessions, it opens the
session list). Leaving only detaches: the session keeps running.

The model's answers start with `●`; tool calls are one line each, with
short names (`read`, `ls`, `search`, `edit`, `write`, `run`) and their
result.

| Key | Action |
|-----|--------|
| `Enter` | Send the message; also while a turn runs (it is queued). |
| `Alt-Enter`, `Shift-Enter` | New line. `Shift-Enter` needs a terminal that reports it. |
| `Up` / `Down` | Earlier messages of the session. |
| `Esc`, `Ctrl-C` | Cancel the running turn; without one, `Ctrl-C` clears the input. |
| `Ctrl-C` twice, `Ctrl-D` on empty input | Detach. |
| `PgUp` / `PgDn`, mouse wheel | Scroll. `Ctrl-Home` / `Ctrl-End`: start / end, and follow again. |
| `Ctrl-O` | Choose the model: type to filter, `Up` / `Down` select, `Enter` changes it, `Esc` closes. |
| `Ctrl-S` | Session list: `Enter` attach, `n` new (workspace, name, then the model), `r` rename, `Space` mark, `d` delete (the marked ones, or the selected one), `/` filter, `Esc` close. |
| `Ctrl-N` / `Ctrl-P` | Attach to the next / previous session. |
| `Shift-Tab` | In the input: the next agent (`build`, `plan`, then yours). |
| `Tab` | Switch to the conversation: `Up` / `Down` select, `Enter` expands a tool call, `o` opens it in a view with all of it (`/` search, `y` copy, `w` wrap), `y` copies the entry, `Y` its code block, `?` shows help. |
| `Ctrl-Y` / `Ctrl-T` | Copy the last answer / show or hide the tool calls of the last turn. |
| `Ctrl-V` / `Alt-V` | Paste a screenshot from the clipboard as `[Image #1]` (or its text); `/image PATH` and dropped image files work too. Models read them when their table has `images = true` (default for `anthropic` and `gemini`). |
| Mouse | Drag to select and copy (wrapped lines joined, markers left out), double click a word, triple click a line; click a tool call for a short look, double click it for the whole result. `Shift`-drag uses the terminal's selection. |

A tool call that needs permission opens a prompt: `y` yes, `a` always (`Tab`
widens the rule, `Enter` confirms), `n` no, `e` no with a message to the model,
`Esc` no and cancel the turn. A turn at its limit asks `y` continue, `n` stop.

Commands: `/help`, `/model [PROVIDER/MODEL]` (without one, choose it as with
`Ctrl-O`; with `--default` also make it the default of new sessions), `/sessions`, `/new [NAME]` (a session in the same workspace; the model
picker starts on `default_model`, so `Enter` takes it), `/attach [NAME]`,
`/rename NAME`, `/status [NAME]`, `/stats [7d|30d|all]`, `/undo [N]` (go back a turn, see below), `/background` (the background commands and what they print), `/lsp` (the language servers; `r` restart, `k` stop), `/mcp` (the MCP servers; `r` restart, `k` stop), `/skills [NAME]` (choose the session's skills; with a name, turn one on or off), `/agent [NAME]` (choose the session's agent; with a name, set it), `/agents running` (every running session with its agent and what it does now; `Enter` attaches, `a` changes its agent), `/settings`, `/theme [NAME]`, `/kill`, `/copy [N|code]`
(the last answer, the one N back, or its last code block), `/diff` (the changes of the last turn), `/instructions` (the project instructions the model got), `/image-gen PATH PROMPT` (an image from the image model, see [Images](#images)), `/detach`, `/quit`. `/` in the empty input lists them:
type to search, `Up` / `Down` select, `Enter` runs, `Tab` completes, `Esc` closes
the list and keeps the text. After `/attach `, `/model `, `/skills ` and `/agent ` a list
offers the session names, models, skills and agents the same way. The list also shows commands of later
versions, dimmed. A message that starts with `/` is written `//…`.

Switching keeps each session's unsent input, scroll position and expanded tool
calls. When the attached session ends, the session list opens.

`/status` shows the attached session, `/status NAME` another one, running or
saved: state, workspace, clients, where it is saved; the model with its key,
context use and settings; the running turn against `[limits]`; and statistics
over the whole session: turns, requests, retries, errors, tokens, time spent
working, tool calls per tool, and questions by answer and client. It updates
while open; `Esc` closes it.

`/stats` opens the same box on its Global tab (`Tab` switches): statistics over
all sessions of the server for the last 7 days, 30 days or all time (`7`, `3`,
`a`): sessions, turns, requests, tokens and working time, a table per model
with its share of the tokens, and a chart of tokens per day. `R` counts again.

`/settings` shows the `[tui]` settings: change one with `Enter` or `Left` /
`Right` and see it at once, `d` sets the default, `s` saves into the config file
(comments and order stay), `Esc` closes. `/theme` lists the themes and previews
the selected one; `Enter` takes it and saves it as the default, `/theme NAME`
does so directly. Besides `terminal`, `dark` and `light`, `sprcode` brings
`atom-one-dark`, `nord`, `gruvbox-dark`, `solarized-light`, `emacs`,
`flexoki-dark`, `flexoki-light`, `material-oceanic`, `monokai`, `nightfox`,
`one-light`, `solarized-dark`, `textual-dark` and `tokyo-night`. Your own themes go
in the config file as `[themes.NAME]` or as files in `~/.config/sprcode/themes/`,
e.g. `themes/mine.toml`:

```toml
base       = "dark"       # terminal | dark | light
background = "#282c34"    # optional: paints the whole screen
text       = "#abb2bf"
accent     = "#61afef"
path       = "#56b6c2"    # the workspace in the session row
model      = "#c678dd"    # the model in the session row
```

The session row starts with the workspace, in the theme's `path` colour,
and the session's name only when it is not the workspace's last
directory; `root:~/ws/project` when the server runs as another OS user
than you (`[tui] user = false` hides it). On a narrow terminal the path is
shortened to `~/w/r/sprcode` before it is left out. After it comes the git
state of the workspace: the branch after a git icon,
how far it is ahead of and behind its upstream as last fetched, and a merge
or rebase in progress (`⎇ main ↑2 ↓1`, `⎇ main (rebase)`, `⎇ @a1b2c3d` on a
detached head; `git:main` in ASCII; `symbols = "nerd"` shows a Nerd
Font's branch glyph instead of `⎇`). The server reads it with a few `git` calls that do not
scan the work tree and run nothing from the repository's configuration;
`[tui] git = false` turns it off, also in a project file. `/status` has a
Git section, and `sprcode ls` a git column (`git` in `--json`).
The row names the session's agent before the model (in the theme's `model`
colour), the session's place among all, `session 1/3`, the context used,
`12.3k/200k 6%` (in the warning colour from 80 %, the error colour from
95 %), and ends with the tokens the session has used, `in 45.1k out 3.2k`.
Input counts the history again with each request, so this is neither the context
size nor a bill.

Without a terminal the TUI exits with `2`; use `sprcode run` or `sprcode chat`.
`[tui]` in the configuration has `symbols`, `mouse` (off: the terminal's own
text selection works), `tool_output_lines`, `tool_preview` (`changes`: diffs and
the end of command output under finished calls; `all`; `none`), `group_tools`
(on: finished calls of one tool in a row show as one line, `▸ Ran 5 commands`,
which a click or `Enter` opens) with `group_tools_min` (2), `clipboard`
(`auto`: OSC 52, plus `wl-copy` / `xclip` / `xsel` / `pbcopy` when local;
`osc52`; `command`; `off`), `timestamps`, `scroll_lines`, `max_fps`,
`activity`, `git` and `user`; `syntax_highlight` colours code blocks, diffs, new files and
commands by their language, with the syntax theme a theme's `code` key names
(`ansi` on the terminal's 16 colours, `atom-one-dark`, `nord`, `gruvbox-dark`,
`monokai`, `tokyo-night` and the other bundled themes' names, `base16-ocean.dark`, `InspiredGitHub`, `Solarized (dark)`, …; each bundled theme
uses the syntax colours of its own scheme), in the grammars `bat` ships (TOML,
TypeScript, TSX, Dockerfile, Terraform, …); `sprcode chat` and the questions of
`sprcode run` highlight the same way, always with `ansi`; `NO_COLOR` turns colours off. `expand_tool_calls = true`
still works and means `tool_preview = "all"`.

While the session works, a line above the input shows what it does, since
when, and the output tokens of the turn:
`✻ Prestidigitating… (14s · ↓ 1.2k tokens · Esc cancel)`. The glyph turns to
the warning colour when the model has been quiet for 30 s.
`tui.activity = "plain"` says `Thinking…` instead of a playful verb, `"off"`
hides the line.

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

`--report` prints a report instead of the answer: the status, findings
with a severity and a place, the changed files, the commands and every
tool call. `--report=json` prints it as JSON for scripts. Without words
the task comes from a pipe:

```sh
sprcode run --report "analyse this repository for security problems"
cat issue.md | sprcode run --report=json > report.json
```

## Sessions in the background

Sessions run in a background server, one per user, which the first session
command starts and which exits after 60 s without sessions and clients. A
session keeps working while no one watches it, and waits only when it needs
a decision: a permission or limit question, or a question from the model.

When a choice is yours (which design, which database), the model can ask
with the `ask_user` tool: one to four questions with options, answered in
the TUI in the place of the input (what you typed is kept) or as numbered lines in `sprcode chat` and `sprcode run`; you
can always type your own answer instead. The turn goes on with the answer.
`ask_user = "deny"` in `[permissions]` turns it off.

The model can start a command in the background (`run_command` with
`background`), such as a development server, and read its output later
with `command_output`; at most 4 run at once. They end with the session or
the server, not with the turn. While one runs, the status row shows
`▶ 1 background`: click it, or type `/background`, to see the commands and
what they print; there `Enter` shows all the output and `s` stops one. The status box (`/status`) lists them too, and a digit
stops one.

`/undo` goes back one turn, `/undo 3` three: the conversation and the files
that the model changed with its file tools. It first shows what it would put
back, delete and move, and warns about files that were changed since;
`Enter` does it, and your message is back in the input to change and send
again. What commands did (`run_command`) stays. The last 20 turns can be
undone, for 30 days, with files of at most 8 MiB. There is no redo, and undo
replaces neither Git commits nor backups. For it, `sprcode` keeps copies of
changed files as they were, secrets included, in its state directory,
readable only by you; they go with the session.

On work with several steps the model keeps a task list with the `todo`
tool. The TUI shows it above the activity line while the turn runs and as
`Tasks 3/5 done` after it and in later turns, until the model updates it;
your next message then also reminds the model of the open items.
`sprcode chat` shows a line for each change, and `sprcode run --report`
includes the last list. `todo = "deny"` in `[permissions]` turns it off.

```sh
sprcode new -d --name api ~/ws/api       # start a session, print its name
sprcode attach api                       # open it in the TUI
sprcode -c                               # go on with this directory's last session
sprcode send -c "and the docs too"       # send to it without attaching
sprcode send api "run the tests and fix what fails"
sprcode new -d --agent plan              # a session with an agent
sprcode ls                               # name, workspace, model, agent, state, age
sprcode chat                             # new session here, chat in the terminal
sprcode chat api                         # chat with a running session
sprcode chat --questions                 # only answer questions, of all sessions
sprcode chat --list                      # open questions, one per line
sprcode chat api allow --id q3           # answer from a script
sprcode kill api                         # end it and delete its saved files
sprcode server status                    # running, pid, sessions
sprcode server stop                      # stop the server; sessions stay saved
sprcode server start                     # start it unless it runs (for scripts)
sprcode ls --label ri3                   # sessions a program created with a label
sprcode export api api.json              # write a session to one file
sprcode import api.json                  # add it again (e.g. on another machine)
```

`sprcode chat` is a plain-text chat: lines you type go to the model, its text
streams back with one line per tool call. `Ctrl-C` cancels the running
turn, `Ctrl-D` detaches (the session keeps working), `/help` lists the
commands (`/cancel`, `/model`, `/usage`, `/status [NAME]`, `/stats [RANGE]`, `/sessions`, `/attach NAME`,
`/new [NAME] [PROVIDER/MODEL]`, `/models`, `/skills [NAME]`, `/agent [NAME]`,
`/agents running`, `/detach`, `/kill`). It shows each question
with the diff or command and reads the answer as a line: `y` allow, `a` always (then a rule), `n` deny, `e` deny
with a message, `c` cancel the turn; for a limit question `y` continue,
`n` stop; for a question from the model an option's number (`1,3: text`
for several, with a text), your own text, `s` skip or `c` cancel.

Sessions are saved as they go, in `~/.local/state/sprcode/sessions/`
(`$XDG_STATE_HOME`), so they survive a server stop, a crash or a reboot.
`sprcode ls` shows them as `saved`, and `sprcode chat NAME` (or `send`) resumes
one with its whole conversation and the rules you allowed. A turn that was
running is interrupted, not continued. If its model is gone from the
configuration, resume with `sprcode chat NAME --model PROVIDER/MODEL`. The
files hold the conversation, including file contents and command output,
so they are readable only by you; API keys are never saved. The
server reloads `config.toml` when it changes; new sessions use the new
file. Tab completion knows session names.

The socket is `$XDG_RUNTIME_DIR/sprcode/server.sock` (or
`/tmp/sprcode-$UID/server.sock`), in a directory only you can read. Details:
[`spec/sessions.md`](spec/sessions.md).

### Writing a client

A program (a panel, an editor plugin, a bridge to a web page) talks to
the server through the socket: one JSON object per line. It does not have
to follow `sprcode`'s versions: it says `bridge: 1` and gets a contract
that keeps old messages working and only adds new ones. Skip what you do
not know (a field, an event, a notice); an `error` carries a `code` to
act on. The whole contract: [`spec/protocol.md`](spec/protocol.md).

```sh
sprcode server start                     # once; exits 0 when it answers
socat - UNIX-CONNECT:"$(sprcode server socket)"
```

```
→ {"type":"hello","bridge":1,"kind":"bridge","name":"my-panel","answers":true}
← {"type":"hello","version":20,"bridges":[1],"features":["seq","client_id","watch","labels","mcp"],"connection":1797183363325,"pid":4242,...}
→ {"type":"request","id":1,"request":{"command":"new","workspace":"/home/me/ws/api","name":"panel-1","labels":["my-panel"]}}
← {"type":"response","id":1,"result":{"ok":{"kind":"session","session":{"id":1797183363354,"name":"panel-1",...}}}}
→ {"type":"request","id":2,"request":{"command":"watch","on":true}}
← {"type":"notice","notice":{"kind":"session_state","session":1797183363354,"name":"panel-1","state":"idle","labels":["my-panel"]}}
← {"type":"response","id":2,"result":{"ok":{"kind":"done"}}}
→ {"type":"request","id":3,"request":{"command":"send","session":"panel-1","text":"run the tests","client_id":"m-1"}}
← {"type":"response","id":3,"result":{"ok":{"kind":"done"}}}
← {"type":"notice","notice":{"kind":"question_opened","session":1797183363354,"question":{"id":"q1","plain":"run_command: cargo test\n…",...}}}
→ {"type":"request","id":4,"request":{"command":"answer","session":"panel-1","question":"q1","answer":{"choice":"allow"}}}
```

`watch` tells about every session without attaching; `attach` with
`since` (the last `seq` you saw) sends only the events you missed; a
`send` retried with the same `client_id` is not queued twice; `ls --label`
and `list` with `label` find your sessions.

## Configuration

Providers and models are defined in `~/.config/sprcode/config.toml`
(`$XDG_CONFIG_HOME/sprcode/config.toml`); `sprcode` has no built-in list. A
minimal file:

```toml
default_model = "anthropic/sonnet"

[providers.anthropic]
api         = "anthropic"
api_key_env = "ANTHROPIC_API_KEY"

[providers.anthropic.models.sonnet]
id             = "claude-sonnet-5-5"
context_window = 200000
```

Google's Gemini models use `api = "gemini"`; the address is built in:

```toml
[providers.gemini]
api         = "gemini"
api_key_env = "GEMINI_API_KEY"

[providers.gemini.models.flash]
id             = "gemini-3.8-flash"
context_window = 1048576
```

Other providers with a Chat Completions API (OpenAI, Ollama, vLLM, …) use
`api = "openai-compatible"` and a `base_url`.

Check it with `sprcode models`, which lists every configured model and marks
the default and providers whose key variable is not set.

To change the default model of new sessions, tick `Space` "Also make it the
default" in the model picker (`Ctrl-O`) before `Enter`, use
`/model NAME --default`, or run `sprcode models --set-default NAME`. All three
write `default_model` into the user file, comments kept; the next `sprcode` start
uses it.

A project can add `.sprcode/config.toml` to set `default_model`, `[commit]`, lower `[limits]` and
stricter `[permissions]`. `SPRCODE_MODEL` overrides `default_model` and
`SPRCODE_THEME` overrides the theme. All keys: [`spec/config.md`](spec/config.md). Sample files to start from
(minimal, Ollama, every key, read-only, for scripts) are in
[`tests/configs/`](tests/configs/readme.md).

## Permissions

Every tool call of the model is allowed, asked about or denied. By default
reading is allowed, and changing files and running commands ask. Moving
and deleting have tools of their own, `move_file` and `delete_file`, so
they are checked by path (in the `edit` group) rather than as `mv` and `rm`
commands. `fetch_url` reads web pages as text; it asks for each host,
rules name hosts (`fetch_url = ["docs.rs", "*.github.com"]`), and local
or private addresses are reached only when a rule names the exact host
(`fetch_url(localhost)`). Rules in `[permissions]` change that, grouped by
action; each key is a tool or a group (`read`, `edit`, `web`):

```toml
[permissions.allow]
run_command = ["ls", "cat", "cargo build", "cargo test", "git status", "git diff"]
edit        = ["src/**", "tests/**"]

[permissions.ask]
run_command = ["git push"]

[permissions.deny]
run_command = ["rm", "sudo", "git push --force"]
read        = [".env*", "secrets/**"]
```

Command patterns match the first words of each command: `git push` also
matches `git push origin main`, and `rm` denies every `rm`, also through
`sudo`, `xargs` or `sh -c`. A command with several parts (`a && b`, pipes,
`$( )`) is checked part by part, and redirections like `> file` are checked
as writes. Nothing outside the workspace (and `extra_dirs`) is ever read or
written. Details, exceptions (`except`) and messages for the model:
[`spec/config.md`](spec/config.md), "Permissions".

Out of the box, `sprcode` keeps well-known secret files from the model:
`.env` and `.env.*` (not `.env.example` and the like), key files (`*.pem`,
`*.key`, `*.p12`, `*.pfx`, `id_rsa`, …), `.netrc` and `.pgpass`. They are
not read, listed or searched, and an allowed command that names one, such
as `cat .env`, asks first. No `allow` rule or `--yes` passes them; to let
the model read one, add it to `builtin_except` in your own config file:

```toml
[permissions]
builtin_except = ["deploy/certs/*.pem"]
```

Two more kinds of built-in rules guard against code that runs later or
around a rule:

- Files in `.git/` are never written by the model's file tools or
  redirections: a hook or `core.fsmonitor` there would make `git` run
  commands without asking. `git` commands still work.
- Options that run another command ask, even when the command is allowed:
  `find -exec`, `git -c`, `git config`, `rg --pre`, `tar --to-command`,
  `rsync -e`, `ssh -o` and the like. So `allow run_command(find)` does not
  allow `find . -exec sh -c '…' ;`. `builtin_except = ["git config"]`
  lifts one of them.

## Security

Commands and language servers never get your provider keys
(`ANTHROPIC_API_KEY`, `GEMINI_API_KEY`, the `api_key_env` of each
provider, …): an allowed `cargo test` runs the repository's code. A project
whose own tests need one keeps it with `[run_command] keep_env =
["OPENAI_API_KEY"]`.

Text from the model and from tools reaches your terminal without escape
sequences, so it cannot write your clipboard or overwrite a question;
questions show hidden characters as `⟨U+202E⟩` instead. An imported
session brings no "always" rules, active skills or queued messages along,
and requests to a provider never
follow a redirect.

On Linux, commands can also run in a sandbox (needs `bwrap`, from the
`bubblewrap` package):

```toml
[sandbox]
enabled = true
network = false          # optional: no network for commands
hide = ["~/.kube"]       # more places that are empty inside
```

Then a command can write only in the workspace, the scratch directory and
`extra_dirs` with write access; `~/.ssh`, `~/.aws`, `~/.gnupg`,
`~/.netrc` and `sprcode`'s own files are empty inside. Questions say
`in sandbox`. Without `bwrap` the command fails rather than run
unprotected. The threat model, what is guarded and what is not:
[`spec/security.md`](spec/security.md).

Release binaries carry the list of their dependencies, so you can check
your installed `sprcode` against advisories published since its release:

```sh
cargo install cargo-audit
cargo audit bin "$(command -v sprcode)"
```

The dependencies are checked against the RustSec database on every push,
daily, and before every release; how a finding is handled is in
`spec/security.md`, "Dependency advisories". `ci/audit.sh` runs the same
check locally.

## Secrets

Before anything goes to the model, `sprcode` replaces API keys, tokens,
passwords and private keys with placeholders like `[secret: github token
#81c0]`: in your messages, in file contents and command output, in the
prompt and in the diff for `sprcode commit`. It knows your providers'
keys and secret-looking environment variables (`*_TOKEN`, `*_KEY`, …),
the formats of common keys, and random values after names like
`password =`. The model, the saved session and the log never get the
value. When the model edits a file that holds one, the value is kept;
commands never get it. Tool lines and the status view say how many were
hidden.

Detection cannot find every secret; keep secret files denied (see
Permissions). Settings, user file only for the switches:

```toml
[secrets]
assignments = false            # only known values and key formats
values_env = ["MY_SERVICE_TOKEN"]
patterns = ["acme_[a-z0-9]{32}"]
allow = ["sk-test-not-a-real-key-000000000"]
```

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

## Project instructions

Each turn, the session reads the project's instruction file at the
workspace root, `AGENTS.md` (or `AGENT.md`, `agent.md`, else `CLAUDE.md`),
and your own `AGENTS.md` next to the user config file
(`~/.config/sprcode/AGENTS.md`), and puts them into the system prompt. So
the model knows the project's build and test commands and conventions
without you asking it to read the file. A change to a file applies from
the next turn; a notice says which files are in use:

```
sprcode: instructions: AGENTS.md (1.1k tokens)
```

The `read_file` rules apply: a file they deny or ask for is left out.
Each file is cut at 32 000 characters, less for a model with a small
context window. `/status` lists the files, and `/instructions` shows the
text the model got, with hidden characters made visible. The file is an
instruction to the model, not configuration: it cannot change
permissions. To turn it off (also in a project file):

```toml
[context]
instructions = false
```

Details: [`spec/context.md`](spec/context.md).

## Language servers

With a language server the model finds definitions, references, types and
callers of a symbol instead of guessing with a regex, and sees at once when
an edit broke the build. The `lsp` tool asks the server for `definition`,
`type_definition`, `implementation`, `references`, `hover`,
`incoming_calls`, `outgoing_calls`, `document_symbols`,
`workspace_symbols` and `diagnostics`. After `edit_file` and `write_file`,
the errors a running server reports for the changed file are added to the
result.

These servers are used when their program is on `PATH`: rust-analyzer
(`.rs`), gopls (`.go`), clangd (C and C++), pyright (`.py`) and
typescript-language-server (`.ts`, `.js`). `sprcode` installs none; with
rustup, `rustup component add rust-analyzer`. Add or change servers in the
user file:

```toml
[lsp]
start = "ask"                 # ask, allow or deny

[lsp.servers.rust-analyzer]   # keys left out come from the built-in one
settings = { checkOnSave = false }

[lsp.servers.ruff]            # serves .py instead of pyright
command    = ["ruff", "server"]
extensions = ["py"]
roots      = ["pyproject.toml"]
```

**Starting a server asks.** A language server runs code of the project
(rust-analyzer runs build scripts and procedural macros), as `cargo build`
does, so the first `lsp` call of a session for a server asks:

```
Start language server rust-analyzer in ~/ws/sprcode?
command: rust-analyzer  It may run build scripts and macros of the project.
[y] yes  [n] no  [e] explain  [Esc] cancel
```

`y` lasts for the session; `n` for the turn. `start = "allow"` (or
`sprcode run --yes`) skips the question, `start = "deny"` or `enabled = false`
turns the tool off. A project's `.sprcode/config.toml` can only turn it off.
Sessions on the same project share one server; it stops after 10 minutes
without use. `/lsp` shows the servers, their state and last error lines,
and restarts or stops one. Details: [`spec/tools-lsp.md`](spec/tools-lsp.md),
"lsp", and [`spec/config.md`](spec/config.md), "LSP".

## MCP servers

`sprcode` speaks the client side of the Model Context Protocol, over
standard input and output, tools only. Name servers in the user file
(a project's `.sprcode/config.toml` may not: a server is a program that
runs as you, outside the sandbox):

```toml
[mcp.servers.ri3]
command = ["ri3-mcp", "--stdio"] # no shell
env     = { RI3_LOG = "warn" }
timeout = 30                     # seconds per call, 1–600
start   = "first-use"            # or "session": when a session starts
```

The background server starts one process per server and workspace when a
turn starts there (or with the session), and stops it after 5 minutes
without use. A server that exits is started again once; a second exit
within a minute leaves it failed until you restart it. It gets your
environment without provider keys and `SPRCODE_*` variables.

Or add and remove one from your shell; this writes the same table, keeps
the rest of the file, and creates the file if there is none. Everything
after `--` is the command:

```sh
sprcode mcp add ri3 -e RI3_LOG=warn --timeout 30 --start session -- ri3-mcp --stdio
sprcode mcp remove ri3       # or: sprcode mcp rm ri3
```

A running server picks the change up: a new server starts at the next
turn (or session), a removed one stops. The commands refuse inside a
command that a session runs.

```sh
sprcode mcp                  # servers, state, tools, last lines of stderr
sprcode mcp restart ri3      # stop and start again; forgets that it failed
sprcode mcp stop ri3
```

`/mcp` shows the same in the status box; `r` restarts, `k` stops. The
tools do not reach the model yet; that is
[RFC 0054](rfcs/0054-external-clients-and-tools.md). Details:
[`spec/tools-mcp.md`](spec/tools-mcp.md).

## Skills

A skill is a directory with a `SKILL.md`: a name, a description and
instructions for the model, maybe with scripts next to it. It is the format
of OpenCode and Claude Code, so skills you have for them work here too.

```markdown
---
name: release-check
description: Steps before tagging a release of a Rust crate.
---

# Release check

1. Run `cargo test` and `cargo clippy` …
```

`sprcode` finds skills in the directories of your user file's `[skills] dirs`,
then in `~/.config/sprcode/skills`, `~/.config/opencode/skills`,
`~/.claude/skills` and `~/.agents/skills`, then in `.sprcode/skills`,
`.opencode/skills`, `.claude/skills` and `.agents/skills` of the workspace,
also in subdirectories (`synced/<id>/<skill>/`). When
two skills have the same name, the earlier
directory wins, so a repository cannot replace one of your skills. `sprcode skills` lists what it finds, and why a file is
skipped.

```toml
[skills]
dirs = ["~/ws/team-skills"]   # searched first
default_dirs = true           # false: only dirs
```

Nothing is used until you turn it on for a session: `/skills` opens a box
(`Space` ticks, `Enter` applies), `/skills NAME` turns one on or off, and
`sprcode run --skill NAME` or `sprcode new --skill NAME` start with it. An active
skill's instructions go into the system prompt, and its directory is
readable (not writable) for the model; its scripts run only as your
command rules allow. The session keeps the text it read, also after a
restart; `/skills` marks a skill whose file changed since. A project's
`.sprcode/config.toml` cannot set `[skills]`. Details:
[`spec/skills.md`](spec/skills.md).

## Agents

An agent is a role for a session: instructions for the model, and maybe a
model, a temperature, a step limit and permission rules of its own.
`sprcode` reads OpenCode's agent files, so agents you have for OpenCode
work here too. Two are built in: `build`, the default, which changes
nothing, and `plan`, which reads and plans: it has no tools that write
files, denies redirections into files, and asks before every command.

```markdown
---
description: Reconstructs and explains legacy C/C++ systems
model: anthropic/sonnet
temperature: 0.2
color: "#7aa2f7"
permission:
  edit: deny
  bash:
    "git log*": allow
    "*": ask
---

Act as a forensic code analyst. Do not modify code.
```

`sprcode` finds agents in your user file's `[agents] dirs`, then in
`~/.config/sprcode/agents` and `~/.config/opencode/agents` (and `agent`),
then the built-in ones, then `.sprcode/agents` and `.opencode/agents` (and
`agent`) of the workspace. The name is the path
without `.md`: `team/reviewer`. When two agents have the same name, the
earlier one wins, so a repository cannot replace `build` or one of yours.
`sprcode agents` lists what it finds, and why a file or key is left out.

```toml
[agents]
dirs = ["~/ws/team-agents"]   # searched first
default_dirs = true           # false: only dirs
default = "plan"              # the agent of new sessions; default "build"
```

Choose one with `/agent` (a box with the agents, `Enter` sets one),
`/agent NAME`, or `Shift-Tab` in the input, which goes round them;
`sprcode new`, `run` and `chat` take `--agent NAME`, and `/agent` works in
`sprcode chat` too. A change applies from the next turn; the conversation
stays. The agent's model replaces the session's, unless you give one with
`--model`.

Rules: an agent's `deny` and `ask` always win, as in the config file. Only
agents from your own directories may also allow more (`allow` rules, a
looser tool default); lists mark them `widens permissions`, and a notice
says so when one is set. An agent of the workspace can only make things
stricter, and so can the agent of an imported session. `sprcode` keys
OpenCode ignores go under `sprcode.permissions`, with the syntax of
`[permissions]`:

```markdown
sprcode:
  permissions:
    allow:
      run_command: ["cargo test", "git diff"]
    deny:
      run_command: ["git push"]
```

The session keeps the agent as it read it, also after a restart; `/agent`
marks one whose file changed since. Subagents (`mode: subagent`) are listed
but not supported yet. Details: [`spec/agents.md`](spec/agents.md).

## Images

With an image model in the user file, the model gets the tool
`generate_image`: it makes icons, placeholder pictures or illustrations
from a prompt and saves them (PNG, JPEG or WebP, by the extension), or
edits images of the workspace you name. It uses OpenAI's image API (or a
server that speaks it) or a Gemini image model; Anthropic makes no images.

```toml
[providers.openai]
api         = "openai-compatible"
base_url    = "https://api.openai.com/v1"
api_key_env = "OPENAI_API_KEY"

[providers.openai.models.image]
id   = "gpt-image-1"
kind = "image"            # an image model: no context_window, never a chat model

[tools]
image_model = "openai/image"
```

Each image costs money, so the call asks by default, also in the scratch
directory; the question shows the whole prompt, the model, the size and the
files. Allow it with `generate_image = ["assets/**"]` in
`[permissions.allow]`; `edit` rules do not cover it. A chat model that reads
images sees what it made and can try again. In the TUI, `o` in the details
view of the call opens the image (locally, not over SSH), and
`/image-gen PATH PROMPT` makes one without asking the chat model. `/status`
and `/stats` count the images per image model. Details:
[`spec/tools-images.md`](spec/tools-images.md).

## Limits

A turn pauses and asks whether to continue after 50 model requests or 120
tool calls, so a confused model cannot loop forever. Change it with:

```toml
[limits]
max_requests   = 50
max_tool_calls = 120
```

A project file may only lower these values. Details:
[`spec/agent-loop.md`](spec/agent-loop.md), "Limits".

## Tokens

Each request sends the whole conversation again, so `sprcode` keeps what
it sends small and cacheable without hiding anything the model needs:

- **Prompt cache.** Requests of a turn start the same, and for
  `anthropic` they are marked for the prompt cache, which bills cached
  input at a fraction of the price. `/usage`, `/status` and `/stats` show
  the cached part: `in 412k (cached 371k)`. Set
  `cache = false` in a provider's table for a proxy that rejects the marks.
- **Old tool results** go to the model as one-line placeholders once the
  results of a session grow large; the model calls the tool again when it
  needs one. Nothing is deleted: the TUI and the saved session keep every
  result.
- **Command output** reaches the model without colour codes, redrawn
  progress lines and long runs of the same line; the TUI shows it as it
  was.
- **Reading an unchanged file again** gives the model a pointer to the
  earlier result it still has.

```toml
[history]
trim_results = true    # false: always send every result whole
keep_results = 20      # results of the newest 20 answers stay whole
min_chars    = 500     # results this size or smaller are never trimmed
trim_after   = 600000  # trim once untrimmed results pass this many characters
```

The default of `trim_after` is lowered for models with a window under
375 000 tokens, to 1.6 characters per token, and that of `keep_results` when
the results are large; a value you set is not.

User file only. Details: [`spec/agent-loop.md`](spec/agent-loop.md),
"Trimmed results". [`bench/`](bench/readme.md) measures the effect on fixed
tasks.

## Logging

`sprcode` logs to `~/.local/state/sprcode/sprcode.log` (or `$XDG_STATE_HOME/sprcode/sprcode.log`).
Set `SPRCODE_LOG=debug` for more detail.

## Release

A tag `vX.Y.Z` releases; the pipelines do the rest (RFC 0020):

1. Move the entries under `Unreleased` in `CHANGELOG.md` into a new section
   `## X.Y.Z - YYYY-MM-DD`.
2. Set `version = "X.Y.Z"` in `Cargo.toml`, run `cargo build` (updates
   `Cargo.lock`), and commit.
3. Push the commit to `main`, then `git tag -a vX.Y.Z -m vX.Y.Z` and push
   the tag, to GitHub and to the GitLab mirror. A tag on a commit that is
   not on `main` releases nothing: the `version` job stops
   (`ci/version.sh on-main`).
4. GitHub audits the dependencies (nothing is built while an advisory
   is open, `ci/audit.sh`), checks, builds all targets (with `cargo
   auditable`), packs, tests the Debian packages,
   and publishes the release with the notes, `SHA256SUMS` and provenance;
   then `cargo publish`, once crates.io is set up (below). GitLab does
   the same, except `cargo publish`: it builds the Linux files (and the
   macOS files on a macOS runner), uploads them with the runner's
   provenance files to its package registry and creates its release.

A version with `-` (`0.2.0-rc.1`) is a pre-release: released on GitHub as
such, not published to crates.io.

crates.io, once:

- The first version is published by hand: `ci/crate.sh`, then
  `cargo publish --locked` with your crates.io token. Publishing cannot be
  undone; a version can only be yanked.
- Then, in the crate's settings on crates.io, add a trusted publisher:
  repository `smolkov/sprcode`, workflow `release.yml`, environment
  `crates-io`. Create the `crates-io` environment in the GitHub repository
  (with yourself as required reviewer, if each publish should wait for
  you). Then set the repository variable `CRATES_IO` to `true`
  (`gh variable set CRATES_IO --body true`); until then the release skips
  crates.io. Later releases publish without a stored token.
- `cargo publish` runs with `--no-verify`: the `check` job already built
  and tested the packed crate, and no dependency's build code runs while
  the token exists.

Settings that guard a release (RFC 0049). `sh ci/settings.sh` checks them
and prints one line each; it changes nothing.

| Setting | Value |
|---------|-------|
| Ruleset on tags | Target tags `refs/tags/v*`, active; restrict creations, updates and deletions; only you in the bypass list. |
| Ruleset on `main` | Active; block force pushes; restrict deletions. No required checks or pull requests, so you can still push directly. |
| Environment `crates-io` | Required reviewer: you; admins cannot bypass; deployment branches and tags: selected, tag `v*`. Every publish then waits for your approval in the browser, which a stolen push credential or a coding agent cannot give. |
| Environment `live` | Created before the `ANTHROPIC_API_KEY` secret is added to it; required reviewer: you; deployment branch `main`. |
| Actions, general | Require actions to be pinned to a full-length commit SHA. |
| Advanced security | Dependabot alerts and security updates on. |

GitLab project settings (RFC 0053):

| Setting | Value |
|---------|-------|
| Protected tags | `v*`, maintainers only. |
| Pipeline schedules | On the default branch: one daily with the variable `SPRCODE_SCHEDULE` = `daily` (the audit only), one on Mondays with `SPRCODE_SCHEDULE` = `weekly` (every job, newest stable Rust and the MSRV). |
| `SPRCODE_ARM_RUNNER` | Optional: the tag of an arm64 runner. Tests on arm64 and installs the arm64 package before a release. |
| `SPRCODE_MACOS_RUNNER` | Optional: the tag of a macOS shell runner with `rustup`. Tests on macOS, and builds the macOS files of a release. |
| Environment `live` | `ANTHROPIC_API_KEY` (masked, protected); protected, with your approval, where the GitLab tier allows it. |

Without the runner variables the GitLab release has the Linux files only.

## Specification

The behaviour is specified in [`spec/`](spec/readme.md); changes are proposed
and decided in [`rfcs/`](rfcs/readme.md) before they are built.

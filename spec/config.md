# Configuration

All providers and models `sprcode` can use are defined in the configuration.
`sprcode` has no built-in list of providers or models: a model that is not in
the configuration cannot be chosen, neither in the TUI nor on the command
line.

Statements marked **(assumption)** need a decision from the user.

## Files

| File                          | Scope   | May define |
|-------------------------------|---------|------------|
| `~/.config/sprcode/config.toml`  | User    | Everything: providers, models, defaults, `[limits]`, `[history]`, `[session]`, `[secrets]`, `[permissions]`, `[commit]`, `[tui]`, `[themes]`, `[lsp]`, `[mcp]`, `[skills]`, `[run_command]`, `[sandbox]`, `[tools]`. |
| `<workspace>/.sprcode/config.toml` | Project | Defaults and limits only: `default_model`, `[limits]` (only lower, see [Limits](#limits)), `[permissions]` (restricted, see [Permissions](#permissions)), `[commit]`, `[lsp]` (restricted, see [LSP](#lsp)), `[secrets]` (only `patterns` and `values_env`, see [Secrets](#secrets)), `[tui]` (only `git = false`). Not providers, models, `[history]`, `[session]`, the rest of `[tui]`, `[themes]`, `[skills]`, `[run_command]`, `[sandbox]`, `[tools]` or `[mcp]`. |

`$XDG_CONFIG_HOME` replaces `~/.config` when it is set.

`permissions.toml` next to the user file holds the saved "always" answers;
only `sprcode` writes it (see [Saved rules](config-permissions.md#saved-rules)).

`sprcode` was called `codeagent` before 1.2.0 (RFC 0051). Since 1.3.0
nothing of the old name is read or moved: not `~/.config/codeagent`,
`~/.local/state/codeagent`, `.codeagent/` or the `CODEAGENT_*` variables;
the user renames them. Two old names still have a warning, because their
rules would otherwise stop applying unseen: a workspace with `.codeagent/`
and no `.sprcode/` gets `.codeagent/ is no longer read; rename it to
.sprcode/` (once per session, as the other configuration warnings), and the
`codeagent:` key of agent files its own ([`agents.md`](agents.md)).

Providers and models are only allowed in the user file. A project file comes
with a repository the user may not trust; if it could define a provider, it
could send the user's API key or code to any address. A project file that
contains `[providers]` is rejected with an error naming the file.

TUI settings and themes are personal, so they are only allowed in the user
file too; a project file with `[tui]` or `[themes]` is rejected the same way.
So is a project file with `[skills]`: a path in it would let a repository
put files from anywhere on the machine into the prompt and make them
readable for the model (see [Skills](#skills)). So is a project file with
`[agents]`: a repository may bring agent files, but it cannot choose which
one runs (see [Agents](#agents)). `[history]` changes what
the model sees of its own work, so it is the user's too, and so is
`[session]`, which decides where the model may write without asking.
`[run_command]` and `[sandbox]` decide what commands get and may do, so a
repository may not set them either (RFC 0035).

Precedence, later wins: user file, project file, environment variables,
command-line options.

`--config FILE` replaces the user file. If `FILE` does not exist, that is a
load error (exit `2`), not the "no user config file" message.

The project file is `.sprcode/config.toml` in the workspace directory itself;
parent directories are not searched. It is read only if it is a regular
file (a link to one counts) of at most 1 MiB; a link to `/dev/zero`, a FIFO
or a larger file is a load error that names the file, `cannot read: not a
regular file` or `cannot read: larger than 1024 KiB`, so that a repository
cannot make `sprcode` block or run out of memory (RFC 0048).

### Environment variables

| Variable | Overrides | Meaning |
|----------|-----------|---------|
| `SPRCODE_MODEL` | `default_model` | Model for new sessions, as a model reference. **(assumption)** |
| `SPRCODE_THEME` | `tui.theme` | Theme for this run. |
| `NO_COLOR` | — | Any value turns all colours off. |
| `SPRCODE_LOG` | — | Log level, see [Logging](#logging). |
| `XDG_CONFIG_HOME`, `HOME` | — | Where the user file is. A relative `XDG_CONFIG_HOME` is ignored. |
| `XDG_STATE_HOME`, `XDG_RUNTIME_DIR` | — | Where the log and saved sessions are, and the server's socket. A relative value is ignored. |

`sprcode` reads its environment once, when it starts (RFC 0026), and every
part of it works with that copy; `src/startup.rs` is the only code that
reads the process, and `ci/check.sh` keeps it so. An empty value counts as
not set. An invalid value is a load error that
names the variable, e.g. `SPRCODE_MODEL: unknown model `gpt``.

Format: TOML. Unknown keys are an error, not ignored, so typos are found.
**(assumption)**

## Permissions

Permissions decide, for every tool call of the model, whether it runs
without asking, asks, or is refused: see
[`config-permissions.md`](config-permissions.md).

## Limits

```toml
[limits]
max_requests   = 50     # model requests per turn before the limit question
max_tool_calls = 120    # tool calls per turn before the limit question
```

Both keys are 1–10000. A project file may set them too; for each key the
lower of the user and the project value is used. What they count and what
happens at the limit: [`agent-loop.md`](agent-loop.md), "Limits".
**(assumption)**

## History

```toml
[history]
trim_results = true    # replace old tool results with placeholders
keep_results = 20      # results of the newest 20 answers stay whole
min_chars    = 500     # results this size or smaller are never trimmed
trim_after   = 600000  # trim once untrimmed results have more characters
compact      = true    # shorten the conversation by itself near the window
compact_at   = 80      # percent of the context window, 50–95
```

Without `trim_after`, the default is lowered for a small window: at most 1.6
characters per token of the model's `context_window`, so 320 000 for 200 000
tokens and 52 428 for 32 768. Without `keep_results`, the default keeps
fewer than 20 answers when they are large: the newest two, and older ones
while all fit into half of `trim_after`. A value in the file is used as
written.

What the keys do: [`agent-loop.md`](agent-loop.md), "Trimmed results".
`keep_results` is 1–100, `min_chars` 0–30 000, `trim_after`
1 000–10 000 000. User file only; like `[limits]`, a change applies to
sessions started after it.

`compact` and `compact_at` (RFC 0062): the conversation is shortened when
the estimate of the next request passes `compact_at` percent of the
model's window (or the window minus `max_output_tokens`, when lower), and
once after a request that is too long. With `compact = false` only
`/compact` shortens. What it does: [`context.md`](context.md), "History
size".

## Session

```toml
[session]
scratch = true         # a scratch directory per session; false: none
undo_commands = true   # /undo also puts back what commands changed
```

The scratch directory: `spec/sessions.md`, "Scratch directory". With
`false` there is no directory, no `TMPDIR` or `SPRCODE_TMP`, no prompt
line and no built-in `allow` rule.

`undo_commands`: `spec/sessions.md`, "What commands changed". With `false`
no state of the workspace is recorded, and undo only names the commands; the
conversation does not show what they changed
([`tools-run.md`](tools-run.md#changes-of-a-command)).

User file only; a change applies to sessions started or resumed after it.

## Context

```toml
[context]
instructions = true   # AGENTS.md and the user's own in the prompt; false: neither
```

Project instructions: [`context.md`](context.md), "Project instructions".
A project file may set `instructions = false` and nothing else in
`[context]`. A change applies to sessions started or resumed after it.

## run_command

```toml
[run_command]
keep_env = ["OPENAI_API_KEY"]   # provider keys commands may keep
```

Commands of `run_command` and language servers run the repository's code
(build scripts, tests, macros), so their environment has no provider keys
(RFC 0035): the `api_key_env` variable of every configured provider, and
`ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `AZURE_OPENAI_API_KEY`,
`GEMINI_API_KEY`, `GOOGLE_API_KEY`, `OPENROUTER_API_KEY`,
`MISTRAL_API_KEY`, `GROQ_API_KEY`, `DEEPSEEK_API_KEY`, `XAI_API_KEY`,
`TOGETHER_API_KEY`, `FIREWORKS_API_KEY`, `COHERE_API_KEY` and
`CO_API_KEY`. Other secret variables (`GITHUB_TOKEN`, `AWS_*`) stay: tasks
need them, and RFC 0030 hides their values in the output.

`keep_env` names variables of that list that commands keep, for a project
whose own tests call a provider's API. A name that is not a variable name
is a load error. User file only.

## Sandbox

```toml
[sandbox]
enabled = false                 # true: run_command runs inside bwrap
network = true                  # false: no network inside
hide = ["~/.kube", "~/.config/gh"]   # more places that are empty inside
```

With `enabled = true` (Linux only; on other systems it is a load error),
`run_command` runs its command with `bwrap` (bubblewrap) (RFC 0035):

- The whole file system is there, read-only; `/tmp` is a private, empty
  directory.
- The workspace, the scratch directory and the `extra_dirs` with `write`
  access can be written. So the write boundary of the file tools holds for
  commands too. Caches outside them (`~/.cargo/registry`, `~/.npm`) are
  read-only; add them to `extra_dirs` if commands must write there.
- These are empty inside: `~/.config/sprcode`, the directory of the
  user file in use (with `$XDG_CONFIG_HOME` or `--config FILE`; when that
  directory is the home directory or above it, only the user file and
  `permissions.toml`), `~/.config/codeagent` and
  `~/.local/state/codeagent` (the directories before 1.2.0 may still hold
  keys, see [Files](#files)), `~/.ssh`, `~/.gnupg`,
  `~/.aws`, `~/.netrc`, the state directory (saved sessions, the log), the
  runtime directory (the server's socket; the scratch directory in it
  stays), and each entry of `hide` (absolute or `~/…`). A directory
  becomes an empty one, a file an empty file; one that does not exist is
  passed over.
- A hidden place stays hidden in a writable directory that holds it (the
  home directory as the workspace), and a writable directory stays
  writable in a hidden place that holds it (the scratch directory). A
  writable directory that is itself a hidden place stays writable.
- `network = false` gives the command no network but loopback, and
  leaves `fetch_url` out of requests (see [`tools-web.md`](tools-web.md)).
- The command gets its own PID namespace and session (`--unshare-pid`,
  `--new-session`, so it cannot type into the terminal), and ends with
  `sprcode`'s process.

If `bwrap` is not on `PATH`, the call is an error: `sandbox: bwrap not
found; install bubblewrap or set sandbox.enabled = false`; the command
never runs without the sandbox. If `bwrap` cannot make namespaces (user
namespaces turned off), its own error is the command's output, with a
non-zero exit. The permission question and the tool's details say
`in sandbox` or `in sandbox, no network` after the working directory.

The sandbox limits what an allowed command can do; it replaces no
question. Language servers, `api_key_cmd`, the clipboard programs and the
`git` of `sprcode commit` do not run in it: the user configured them,
the model did not ask for them. User file only.

## Secrets

```toml
[secrets]
redact = true          # hide secrets from the model; false: send text as it is
assignments = true     # also `password = "…"` and the like with random values
values_env = ["MY_SERVICE_TOKEN"]            # more variables whose values are secret
patterns = ["acme_[a-z0-9]{32}"]             # more key formats (regular expressions)
allow = ["sk-test-not-a-real-key-000000000"] # values that are never hidden
```

What is hidden and where: [`agent-loop.md`](agent-loop.md), "Secrets"
(RFC 0030). `redact`, `assignments` and `allow` are user file only. A
project file may add `patterns` and `values_env`, which only hide more;
the other keys there are an error. A pattern that is not a regular
expression is an error. A change applies to sessions started or resumed
after it, and to `sprcode commit`.

## LSP

Language servers for the `lsp` tool (see [`tools-lsp.md`](tools-lsp.md), "lsp").
In the user file; a project file may only turn them off (see below).

```toml
[lsp]
enabled = true                # false: no lsp tool, no servers
builtin = true                # the built-in servers below, if on PATH
start = "ask"                 # starting a server: ask, allow or deny
diagnostics_after_edit = true # errors of a running server after edits
start_timeout_s = 60          # waiting for initialize, 1–3600
request_timeout_s = 20        # waiting for each answer, 1–600

[lsp.servers.rust-analyzer]
# Sent as initializationOptions, and in answer to workspace/configuration.
settings = { checkOnSave = false }

[lsp.servers.ruff]
command    = ["ruff", "server"]
extensions = ["py", "pyi"]
roots      = ["pyproject.toml", "ruff.toml"]
env        = { RUFF_CACHE_DIR = "/tmp/ruff" }
```

| Key | Meaning |
|-----|---------|
| `command` | Program and arguments; the program is looked for on `PATH` or absolute. Talks over standard input and output. |
| `extensions` | File extensions it serves, without the dot. |
| `roots` | Names of files or directories that mark a project root, looked for upwards from the file, stopping at the workspace (or the extra directory the file is in). Relative, no `..`, not starting with `/` or `~`. None, or none found: the workspace is the root. |
| `settings` | A table, sent as `initializationOptions`. For `workspace/configuration`, a section named in it gets that part, any other section the whole table. |
| `env` | Extra environment variables. |

Server names have letters, digits, `.`, `_` and `-`.

**Built-in servers.** With `builtin = true`, these are used when their
program is an executable file in an absolute `PATH` entry:

| Server | Command | Extensions | Roots |
|--------|---------|------------|-------|
| rust-analyzer | `rust-analyzer` | `rs` | `Cargo.toml` |
| gopls | `gopls` | `go` | `go.mod` |
| clangd | `clangd` | `c`, `h`, `cc`, `cpp`, `hpp` | `compile_commands.json`, `.clangd` |
| pyright | `pyright-langserver --stdio` | `py`, `pyi` | `pyproject.toml`, `setup.py` |
| typescript-language-server | `typescript-language-server --stdio` | `ts`, `tsx`, `js`, `jsx` | `package.json`, `tsconfig.json` |

- A table named like a built-in server changes it: the keys it leaves out
  come from the built-in one, so `[lsp.servers.rust-analyzer]` with only
  `settings` is enough. `command = []` turns a built-in server off, and is
  allowed only for built-in names.
- Any other server needs `command` and `extensions`. Its program is not
  looked for on `PATH` when loading; a missing program is a start error.
- One extension has one server: two user servers for one extension are a
  load error. A built-in server gives up only the extensions a user server
  takes, so with `ruff` on `py`, `pyright` still serves `pyi`.

**Permissions.** `lsp` is a tool key, default `allow`, and in the `read`
group; its rules match the file asked about. Starting a server is a
question of its own, because a language server runs code of the project
(build scripts, macros, plugins), as `cargo build` does:

- `start = "ask"` (the default) asks once per server and session (see
  [`tools-lsp.md`](tools-lsp.md), "lsp"). Where no one can answer (`sprcode run`
  without a terminal, `--no-ask`), the tool is not offered.
- `"allow"` starts servers without asking; `--yes` in `sprcode run` does too.
- `"deny"` never starts servers; the tool is not offered.

**Project files.** A server is a command that runs, so a project file may
set only `enabled = false` and `start = "deny"` in `[lsp]`, and nothing
else; any other key or value is a load error naming it.

**Processes.** The sprcode server (or the `sprcode run` process) owns one process
per server and project root, shared by its sessions:

- It starts on the first call that needs it, after the start question,
  in the root, in a process group of its own, with the environment of the
  sprcode server plus `env`; `initialize` gets the root, the client
  capabilities `sprcode` handles and `settings`.
- A request waits for the `initialize` answer, up to `start_timeout_s`.
  While the server reports work in progress (indexing), a request without
  an answer within `request_timeout_s` gives the "still indexing" error.
- A server without requests for 10 minutes is stopped (`shutdown`, `exit`,
  then its process group is killed after 2 s). All stop when the sprcode
  server stops, after a `sprcode run` turn, and when `[lsp]` changes on
  reload.
- A crashed or failed server starts again on the next call; after the
  second crash in 5 minutes it stays failed until `/lsp restart` or a
  reload that changes `[lsp]`.
- Its standard error goes to the log at `debug`; the last 50 lines are kept
  for `/lsp` and error results.
- Files asked about are opened with their text from disk and kept in sync:
  before each request, an open file that changed on disk gets `didChange`
  with the full text. At most 50 files stay open; the least recently used
  is closed. Files outside the workspace and `extra_dirs` are never opened.
  Other files the server watches itself.
- Requests from the server: `workspace/configuration` gets `settings`;
  `window/workDoneProgress/create` and `client/registerCapability` are
  acknowledged; `window/showMessageRequest` gets no choice;
  `workspace/applyEdit` is answered with `applied: false`; anything else
  gets "method not found".
- A malformed message fails the server, never the session: a header
  without `Content-Length`, a header line over 1 KiB, a body over 64 MiB or
  a body that is not JSON-RPC.

## MCP

MCP servers whose tools `sprcode` can use (RFC 0057; see
[`tools-mcp.md`](tools-mcp.md)). Only in the user file: a project file,
an agent file, a skill or an imported session cannot add or change one.

```toml
[mcp.servers.ri3]
command = ["ri3-mcp", "--stdio"] # program and arguments; no shell
env     = { RI3_LOG = "warn" }   # added to the environment
timeout = 30                     # seconds per call, 1–600; default 30
start   = "first-use"            # "first-use" (a turn starts) or "session"
```

- A server name is 1 to 32 characters of `a-z`, `0-9` and `-`; another
  name is a load error.
- `command` is required and its program must not be empty. An `env` name
  must not be empty or hold `=`.
- Unknown keys are load errors.
- A reload that changes or removes a server's table stops its processes;
  the other servers keep running.
- `sprcode mcp add` and `remove` write a server's table from the command
  line (see [`command.md`](command.md), "sprcode mcp").

## Commit

Settings for commit messages, used by `sprcode commit` and the TUI command
`/commit` (see [`commit.md`](commit.md)).
Allowed in the user and the project file.

```toml
[commit]
model   = "local/qwen"   # model for commit messages; default: default_model (sprcode commit), the session model (/commit)
trailer = "Co-Authored-By: sprcode <sprcode@localhost>"   # added after the body; default: none
```

## Skills

Where skills are found (see [`skills.md`](skills.md)). User file only.

```toml
[skills]
# More directories with skills, searched before the default ones. Absolute,
# or starting with ~/. A skill here wins over one of the same name elsewhere.
dirs = ["~/ws/team-skills", "/opt/skills"]

# Search the default directories of OpenCode, Claude Code and .agents, in
# the home directory and in the workspace. Default: true.
default_dirs = true
```

- `dirs`: a list of paths, absolute or starting with `~/`; a relative path
  is a load error naming the entry. Default: empty. A directory that does
  not exist is a warning when skills are listed, not a load error.
- `default_dirs = false` searches only `dirs`. With `true`, the workspace's
  own skill directories are searched too, although a project file may not
  have `[skills]`.

## Agents

Where agents are found, and the agent of a new session (see
[`agents.md`](agents.md)). User file only: a repository may bring agent
files, but it cannot choose which one runs.

```toml
[agents]
# More directories with agents, searched before the default ones. Absolute,
# or starting with ~/. An agent here wins over one of the same name elsewhere.
dirs = ["~/ws/team-agents"]

# Search sprcode's and OpenCode's directories, in the home directory and
# in the workspace. Default: true.
default_dirs = true

# The agent of a new session. Default: "build".
default = "build"
```

- `dirs`: as `skills.dirs`. A directory that does not exist is a warning
  when agents are listed, not a load error.
- `default`: an agent name (`agents.md`, "Format"); another text is a load
  error. A name that is not found is a warning when a session starts, and
  `build` is used.

## Tools

Settings for tools that need more than permissions. User file only; a
project file with `[tools]` is a load error, as it cannot name providers
either.

```toml
[providers.openai.models.image]
id   = "gpt-image-1"
kind = "image"

[tools]
# The image model of generate_image and /image-gen (RFC 0047). Unset: the
# tool is not offered.
image_model = "openai/image"

# Tools the model does not get, in any session (RFC 0067). Default: none.
disabled = ["fetch_url", "todo", "lsp"]
```

- `image_model` names a model with `kind = "image"`, as a model reference
  (the short form works when one provider has the name). An unknown name
  is a load error (`unknown image model`), and so is a chat model (`is a
  chat model; set kind = "image" on an image model`).
- See [`tools-images.md`](tools-images.md).
- `disabled` names tools of the table in [`tools.md`](tools.md); no groups.
  Their definitions are not sent and the system prompt does not name them,
  so each request is smaller (see [`tools.md`](tools.md), "Tools turned
  off"). A name given twice counts once; an unknown name is a load error.
  - `run_command` leaves out `command_output` too; `command_output` on its
    own is a load error, as nobody could read or stop background commands.
  - `lsp` is the same as `[lsp] enabled = false`.
  - `generate_image`: the model does not get it; `/image-gen` still works.
  - `report` is a load error: only `sprcode run --report` offers it.
- A change of `disabled` applies to sessions started after it.

## TUI

`[tui]` and `[themes]`: see [`config-tui.md`](config-tui.md).

## Writing the user file

The TUI reads `[tui]`, `[themes]` and the theme files itself: when it starts,
on `config_reloaded`, and when `/settings` or `/theme` opens. A change applies
at once to the running TUI. An invalid change keeps the previous settings and
shows the error in the status line.

`sprcode` writes the user file only from `/settings` and `/theme` (see
[`tui-settings.md`](tui-settings.md), "Settings"), which set or remove keys of `[tui]`, and from
the model picker's default tick, `/model … --default` (TUI and `sprcode chat`) and
`sprcode models --set-default`, which set `default_model` (RFC 0021), and from
`sprcode mcp add` and `remove`, which add or remove `[mcp.servers.NAME]` (RFC 0061,
see [`command.md`](command.md), "sprcode mcp"). It keeps the
rest of the file, comments and order included; it checks the new text as
loading would and writes nothing if that fails; for `[tui]` it also writes
nothing if the file changed since it was read; it replaces the file atomically
with its mode kept, through a link to its target.

- `default_model` is written as the full `provider/model`, also when the
  short form was given. An existing key keeps its place and the comment on
  its line; a new one goes before the first table.
- The project file is never written: it comes with the repository.
- `sprcode mcp add` and `remove` check the new `[mcp]` as loading would, and
  the whole new text too if the file loaded before, so a file that has
  only servers can still be added to. Without a user file, `add` creates
  it with mode `0600`.
- `SPRCODE_MODEL` and a project file's `default_model` still win over the saved
  value; the clients say so after the save.

## Providers and models

```toml
# Model used for new sessions unless another one is chosen.
# Written as "<provider>/<model>", using the names defined below.
default_model = "anthropic/sonnet"

[providers.anthropic]
api         = "anthropic"                 # API type, see below
api_key_env = "ANTHROPIC_API_KEY"         # environment variable with the key

[providers.anthropic.models.sonnet]
id                = "claude-sonnet-5-5"   # model id sent to the API
context_window    = 200000                # tokens
max_output_tokens = 64000

[providers.anthropic.models.opus]
id                = "claude-opus-5-5"
context_window    = 200000
max_output_tokens = 64000

[providers.local]
api      = "openai-compatible"
base_url = "http://localhost:11434/v1"    # e.g. Ollama; no key needed

[providers.local.models.qwen]
id             = "qwen3-coder:30b"
context_window = 32768

[providers.gemini]
api         = "gemini"                    # Google's Gemini API (RFC 0032)
api_key_env = "GEMINI_API_KEY"

[providers.gemini.models.flash]
id                = "gemini-3.8-flash"
context_window    = 1048576
max_output_tokens = 65536

[providers.gemini.models.hydrogen]
id                = "gemini-4-hydrogen"
context_window    = 1048576
max_output_tokens = 65536
```

### Provider keys

| Key            | Required | Meaning |
|----------------|----------|---------|
| `api`          | yes      | API type: `anthropic`, `openai-compatible` or `gemini` (RFC 0032). Decides which adapter encodes requests and decodes answers, see [`providers.md`](providers.md). |
| `base_url`     | no       | API address. Default: the official address of the API type (`https://api.anthropic.com`, `https://generativelanguage.googleapis.com`). Required for `openai-compatible`. |
| `api_key`      | no       | The API key itself. Only for a user file that nobody else can read; prefer `api_key_env` or `api_key_cmd`. Must not be empty. |
| `api_key_env`  | no       | Name of the environment variable that holds the API key. |
| `api_key_cmd`  | no       | Command whose output is the API key, e.g. `pass show anthropic`. Run with `sh -c` once when the provider is first used; it must finish within 30 s. The trailing newline is removed. Empty output or a non-zero exit is an error that shows the command's standard error. **(assumption)** |
| `timeout_s`    | no       | Request timeout in seconds. Default 300. |
| `max_retries`  | no       | Retries for network errors and rate limits. Default 3. |
| `cache`        | no       | `true` or `false`: mark requests for the provider's prompt cache (`anthropic`; see [`providers.md`](providers.md), "anthropic"). Default `true`. The openai-compatible and gemini APIs cache without marks and ignore it. |

At most one of `api_key`, `api_key_env` and `api_key_cmd` is set. With none,
requests are sent without a key. A user file that holds an `api_key` and
that others may read (any of the mode bits `077`) gives a warning, not an
error (RFC 0035): `config.toml: api_key is readable by other users (mode
0644); run chmod 600 config.toml`. `sprcode run` prints it on standard
error, the TUI shows it as a notice when it starts. Providers, and so `api_key`, are only allowed
in the user file, never in a project file. The key is never written to a log
or shown in the TUI.

### Model keys

| Key                 | Required | Meaning |
|---------------------|----------|---------|
| `id`                | yes      | Model id the provider's API expects. For `gemini` it is part of the request path, so `/`, `?` and `#` are a load error. |
| `display_name`      | no       | Name shown in the TUI. Default: the model's config name. |
| `context_window`    | yes      | Maximum context size in tokens; used for the header gauge, trimming and shortening the conversation (RFC 0062). Not for an image model. |
| `max_output_tokens` | no       | Maximum tokens per answer. Default: provider default. |
| `temperature`       | no       | Sampling temperature. Default: provider default. |
| `kind`              | no       | `chat` (default) or `image` (RFC 0047). An image model makes images for `generate_image` ([Tools](#tools)); it needs no `context_window`, does not read images, is never a session's model (not in `default_model`, `--model`, `/model`, `commit.model`, `SPRCODE_MODEL` or the model picker) and is listed by `sprcode models` with `image`. On an `anthropic` provider it is a load error. |
| `images`            | no       | `true` or `false`: the model reads images in messages (RFC 0034, [`tui-conversation.md`](tui-conversation.md), "Images"). Default `true` for `anthropic` and `gemini`, `false` for `openai-compatible`, where many local models read only text. A message with images to a model without is refused. A model set to `true` that refuses an image gets text notes instead for the rest of the session ([`agent-loop.md`](agent-loop.md), "Errors"). |

### Model references

A model is referred to as `<provider>/<model>`, using the names of the config
tables, e.g. `anthropic/opus` or `local/qwen`. This is the form used by
`default_model`, `--model`, `/model`, `sprcode ls` and the TUI. If only one
provider defines a model with that name, the provider part may be left out
(`--model opus`). **(assumption)**

## Validation

The configuration is checked when it is loaded. Errors name the file, line and
key, e.g. `config.toml:14: providers.local.models.qwen: missing context_window`.

It is an error when:

- no provider or no model is defined;
- `default_model` is missing or does not name a defined model;
- a provider has an unknown `api`, more than one of `api_key`, `api_key_env`
  and `api_key_cmd`, or an empty `api_key`;
- an `openai-compatible` provider has no `base_url`;
- `base_url` does not start with `http://` or `https://`;
- a provider or model name is empty or contains `/`;
- a model has an unknown `kind`, or `kind = "image"` on an `anthropic`
  provider; `tools.image_model` names no image model;
- `tools.disabled` has an unknown name, `report` or `command_output`;
- a chat model has no `context_window`, a model no `id`, or a number is out of range:
  `context_window` and `max_output_tokens` at least 1, `timeout_s` 1–86400,
  `max_retries` 0–100, `temperature` 0–2, `tui.max_fps` 1–120, `tui.group_tools_min` 2–100,
  `limits.max_requests` and `limits.max_tool_calls` 1–10000;
- `commit.model`, `tui.theme`, `SPRCODE_MODEL` or `SPRCODE_THEME` names something
  that is not defined;
- a key in `[permissions.allow]`, `[permissions.ask]` or
  `[permissions.deny]` is not a tool or group, its value is not a list of
  strings, or a pattern is empty or invalid;
- a command pattern has unbalanced quotes, or uses `|` in an `allow` rule;
- a detailed rule has no `action` or `tools`, mixes file tools,
  `run_command` and `fetch_url`, has a pattern list that does not fit its
  tools (`paths` for file tools, `commands` for `run_command`, `hosts` for
  `fetch_url`), or has a `message` with `action = "allow"`;
- a host pattern has a scheme, path or port, or `*` other than a leading
  `*.` of a name;
- a path pattern ends in `/`;
- an `extra_dirs` entry is not absolute or `~/`, or has an unknown `access`;
- `[lsp]` has a server name with other characters than letters, digits,
  `.`, `_` and `-`, a server without `command` or `extensions` that is not
  built in, `command = []` for a server that is not built in, an extension
  written with its dot, a root that is absolute or has `..`, an `env` name
  that is not a variable name, two servers for one extension, or
  `lsp.start_timeout_s` outside 1–3600 or `lsp.request_timeout_s` outside
  1–600; or a project file's `[lsp]` has more than `enabled = false` and
  `start = "deny"`.

All errors found are reported, one per line; a TOML syntax error stops at
the first one.

A missing API key (variable not set, command fails) is not a load error; it
is reported when the provider is first used, in the session that uses it, so
other providers still work.

If there is no user config file at all, `sprcode` explains where to create it
and prints an example, then exits with code `2`.

## Logging

`sprcode` writes a log to `$XDG_STATE_HOME/sprcode/sprcode.log` (default
`~/.local/state/sprcode/sprcode.log`), appending to it. It never logs to the
terminal. **(assumption)**

- The environment variable `SPRCODE_LOG` sets the level filter, e.g. `debug`
  or `sprcode=trace` (syntax of `tracing`'s `EnvFilter`). Default `info`; an
  invalid value falls back to `info`.
- If the log file cannot be opened, the server and `sprcode run` print one
  warning on standard error and run without a log; other commands run
  without one quietly (RFC 0026).
- All processes write the same file; each line starts with the process and
  its id: `server[4242]`, `client[4301]`, `run[4410]`.
- API keys and other secrets are never written to the log, and neither
  are file contents or command output.
- The log file is created with mode `0600` and its directory with mode
  `0700`; a wider mode of an existing file or directory is narrowed when
  `sprcode` starts.

## Reloading

The server reads the configuration when it starts and again when the user
file changes. It checks the file's modification time and size every 2 s;
an editor that replaces the file is noticed the same way.

- A valid new configuration applies to new sessions and to the model pickers
  at once; every client gets the notice `config_reloaded`.
- An invalid new configuration is rejected; the server keeps the previous one
  and sends the errors to every client (`config_rejected`), which shows
  them. A server never starts with an invalid configuration.
- `SPRCODE_MODEL` and `SPRCODE_THEME` are read by each client, not by the server:
  `sprcode new` sends its `--model` or `SPRCODE_MODEL` to the server, which
  checks it.
- A running session keeps its provider and model even if they were removed or
  changed in the configuration; its next model change must pick a model that
  exists. The TUI marks such a model as "not in config".
- The project file is read when a session is created in that workspace.
- When `[lsp]` differs from the one before, all language servers stop and
  their crashes are forgotten; they start again on the next call.
- `[skills]` applies to the next `skills` and `set_skills` request; sessions
  keep the skills they have active, with their saved text.

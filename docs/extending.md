# Extending sprcode

| You want to | Use |
|---|---|
| Tell the model about your project | [Project instructions](#project-instructions) |
| Give it instructions for a kind of task | [Skills](#skills) |
| Give a session a role, model and rules | [Agents](#agents) |
| Let it look up symbols and see build errors | [Language servers](#language-servers) |
| Run Model Context Protocol servers | [MCP servers](#mcp-servers) |
| Let it make images | [Images](#images) |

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

Details: [`spec/context.md`](../spec/context.md).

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

### Where skills are found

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

### Turn a skill on

Nothing is used until you turn it on for a session: `/skills` opens a box
(`Space` ticks, `Enter` applies), `/skills NAME` turns one on or off, and
`sprcode run --skill NAME` or `sprcode new --skill NAME` start with it. An active
skill's instructions go into the system prompt, and its directory is
readable (not writable) for the model; its scripts run only as your
command rules allow. The session keeps the text it read, also after a
restart; `/skills` marks a skill whose file changed since. A project's
`.sprcode/config.toml` cannot set `[skills]`. Details:
[`spec/skills.md`](../spec/skills.md).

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

### Where agents are found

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

### Choose an agent

Choose one with `/agent` (a box with the agents, `Enter` sets one),
`/agent NAME`, or `Shift-Tab` in the input, which goes round them;
`sprcode new`, `run` and `chat` take `--agent NAME`, and `/agent` works in
`sprcode chat` too. A change applies from the next turn; the conversation
stays. The agent's model replaces the session's, unless you give one with
`--model`.

### Permissions of an agent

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
but not supported yet. Details: [`spec/agents.md`](../spec/agents.md).

## Language servers

With a language server the model finds definitions, references, types and
callers of a symbol instead of guessing with a regex, and sees at once when
an edit broke the build. The `lsp` tool asks the server for `definition`,
`type_definition`, `implementation`, `references`, `hover`,
`incoming_calls`, `outgoing_calls`, `document_symbols`,
`workspace_symbols` and `diagnostics`. After `edit_file` and `write_file`,
the errors a running server reports for the changed file are added to the
result.

### Supported servers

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

### Starting a server asks

A language server runs code of the project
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
and restarts or stops one. Details: [`spec/tools-lsp.md`](../spec/tools-lsp.md),
"lsp", and [`spec/config.md`](../spec/config.md), "LSP".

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

### Add and remove from the shell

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

### Check and restart

```sh
sprcode mcp                  # servers, state, tools, last lines of stderr
sprcode mcp restart ri3      # stop and start again; forgets that it failed
sprcode mcp stop ri3
```

`/mcp` shows the same in the status box; `r` restarts, `k` stops. The
tools do not reach the model yet; that is
[RFC 0054](../rfcs/0054-external-clients-and-tools.md). Details:
[`spec/tools-mcp.md`](../spec/tools-mcp.md).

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
[`spec/tools-images.md`](../spec/tools-images.md).

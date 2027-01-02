<div align="center">

<img src="docs/assets/logo.svg" alt="sprcode logo" width="112" height="112">

# sprcode

**An AI coding agent for your terminal that asks before it acts.**

[![CI](https://github.com/smolkov/sprcode/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/smolkov/sprcode/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/smolkov/sprcode)](https://github.com/smolkov/sprcode/releases)
[![crates.io](https://img.shields.io/crates/v/sprcode)](https://crates.io/crates/sprcode)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)

[Quick start](#quick-start) · [Everyday use](#everyday-use) · [Documentation](#documentation) · [Changelog](CHANGELOG.md)

</div>

Describe a task in plain language. `sprcode` sends it to a large language
model, runs the tool calls the model asks for (read and edit files, run
commands, ask a language server), and shows you every change and command.

## Why sprcode

- **You stay in control.** Changing files and running commands ask first,
  until your [permission rules](docs/security.md#permissions) allow them.
- **Sessions keep working.** They run in the background after you close the
  terminal, and wait only when they need a decision. They are saved, so you
  can resume them after a reboot.
- **Your choice of model.** Anthropic, Gemini, OpenAI, or a local model with
  Ollama or vLLM.
- **Secrets are redacted.** API keys, tokens and passwords that `sprcode`
  detects are replaced before anything goes to the model.
- **You see every change.** Below an edit or a command (`cargo fmt`, a script)
  the conversation shows a diff of the files it changed.
- **Undo.** `/undo` takes back a turn, with the files that the model's edits
  and commands changed.
- **Long tasks fit.** Near the model's context window the conversation is
  shortened to a summary by itself, or with `/compact`; nothing is deleted.
- **Fits your setup.** It reads `AGENTS.md`, and the skills and agents you
  have for other tools.

## Quick start

**1. Install.** With Rust and a C compiler:

```sh
cargo install sprcode --locked
```

Without Rust, use a [binary for Linux or macOS, or the Debian
package](docs/install.md).

**2. Add a model.** Put this into `~/.config/sprcode/config.toml`:

```toml
default_model = "anthropic/sonnet"

[providers.anthropic]
api         = "anthropic"
api_key_env = "ANTHROPIC_API_KEY"

[providers.anthropic.models.sonnet]
id             = "claude-sonnet-5-5"
context_window = 200000
```

For Gemini, OpenAI or Ollama, see [Configuration](docs/configuration.md).

**3. Set your key and check it.** `sprcode models` marks a provider whose key
is missing:

```sh
export ANTHROPIC_API_KEY="your-key"
sprcode models
```

**4. Start** in your project:

```sh
cd ~/my-project
sprcode
```

## Everyday use

| Command | What it does |
|---------|--------------|
| `sprcode` | Start a session in the current directory. |
| `sprcode -c` | Continue the last session there. |
| `sprcode "fix the failing test"` | Run one task, print the answer and exit. |
| `sprcode ls` | List your sessions. |
| `sprcode attach NAME` | Return to a session. |
| `sprcode commit` | Print a commit message for the staged changes. |

In a session:

| Key | What it does |
|-----|--------------|
| `Enter` | Send the message. |
| `Alt-Enter` | New line. |
| `Esc` | Cancel the running turn. |
| `Ctrl-O` | Choose the model. |
| `Shift-Tab` | Next agent, e.g. `plan`, which plans without editing files. |
| `Ctrl-S` | List the sessions. |
| `/` | List all commands. |
| `Ctrl-D` | Leave; the session keeps running. |

When `sprcode` asks for permission, answer `y` yes, `n` no, or `a` always:
for this session, or [saved](docs/security.md#saved-answers) for the
workspace or everywhere. `/permissions` shows the rules in effect.

## Documentation

| Guide | What is in it |
|-------|---------------|
| [Install](docs/install.md) | Binaries, Debian package, verification, shell completion |
| [Configuration](docs/configuration.md) | Providers and models, limits, token use, logging |
| [The terminal interface](docs/tui.md) | All keys and slash commands, status, themes, settings |
| [Tasks and sessions](docs/sessions.md) | All commands, scripts and reports, background sessions, undo |
| [Permissions and security](docs/security.md) | Rules, secret files, sandbox, redaction |
| [Extending sprcode](docs/extending.md) | Project instructions, skills, agents, language servers, MCP, images |
| [Writing a client](docs/clients.md) | Control sessions from your own program |
| [Development](docs/development.md) | Build, pipeline scripts, releases |

The exact behaviour is defined in the [specification](spec/readme.md).

## Project status

`sprcode` is in active development; [`todo.md`](todo.md) lists what comes
next. Not finished yet: the `/commit` dialog in the TUI (`sprcode commit`
works), and passing the tools of [MCP servers](docs/extending.md#mcp-servers)
to the model.

Found a bug or missing something? [Open an
issue](https://github.com/smolkov/sprcode/issues). To build and test it
yourself, see [Development](docs/development.md).

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or
[MIT](LICENSE-MIT), at your option.

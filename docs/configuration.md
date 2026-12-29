# Configuration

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

## Gemini

Google's Gemini models use `api = "gemini"`; the address is built in:

```toml
[providers.gemini]
api         = "gemini"
api_key_env = "GEMINI_API_KEY"

[providers.gemini.models.flash]
id             = "gemini-3.8-flash"
context_window = 1048576
```

## OpenAI, Ollama and others

Other providers with a Chat Completions API (OpenAI, Ollama, vLLM, …) use
`api = "openai-compatible"` and a `base_url`.

## Check the configuration

Check it with `sprcode models`, which lists every configured model and marks
the default and providers whose key variable is not set.

## Default model

To change the default model of new sessions, tick `Space` "Also make it the
default" in the model picker (`Ctrl-O`) before `Enter`, use
`/model NAME --default`, or run `sprcode models --set-default NAME`. All three
write `default_model` into the user file, comments kept; the next `sprcode` start
uses it.

## Project file and environment

A project can add `.sprcode/config.toml` to set `default_model`, `[commit]`, lower `[limits]` and
stricter `[permissions]`. `SPRCODE_MODEL` overrides `default_model` and
`SPRCODE_THEME` overrides the theme. All keys: [`spec/config.md`](../spec/config.md). Sample files to start from
(minimal, Ollama, every key, read-only, for scripts) are in
[`tests/configs/`](../tests/configs/readme.md).

[Permissions, the sandbox and secrets](security.md), [the TUI](tui.md#settings)
and [skills, agents and servers](extending.md) have guides of their own.

## Limits

A turn pauses and asks whether to continue after 50 model requests or 120
tool calls, so a confused model cannot loop forever. Change it with:

```toml
[limits]
max_requests   = 50
max_tool_calls = 120
```

A project file may only lower these values. Details:
[`spec/agent-loop.md`](../spec/agent-loop.md), "Limits".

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
compact      = true    # shorten the conversation by itself near the window
compact_at   = 80      # at this percent of the window, 50–95
```

The default of `trim_after` is lowered for models with a window under
375 000 tokens, to 1.6 characters per token, and that of `keep_results` when
the results are large; a value you set is not.

Near the window the conversation is shortened to a summary
([Long conversations](sessions.md#long-conversations)); `compact = false`
leaves that to `/compact`.

Each request also carries the definitions of the tools, about 9 600
characters in all. Turn off those you do not use:

```toml
[tools]
disabled = ["fetch_url", "todo", "lsp"]    # 2 600 characters less per request
```

The names are those of [`spec/tools.md`](../spec/tools.md). `run_command`
takes `command_output` along. It applies to new sessions. This only saves
tokens: to forbid something, use `[permissions]` ([Security](security.md)),
as a model without `edit_file` can still change files with `run_command`.

User file only. Details: [`spec/agent-loop.md`](../spec/agent-loop.md),
"Trimmed results", and [`spec/context.md`](../spec/context.md), "History
size". [`bench/`](../bench/readme.md) measures the effect on fixed
tasks.

## Logging

`sprcode` logs to `~/.local/state/sprcode/sprcode.log` (or `$XDG_STATE_HOME/sprcode/sprcode.log`).
Set `SPRCODE_LOG=debug` for more detail.

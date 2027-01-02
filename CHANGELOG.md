# Changelog

All notable changes to `sprcode`. One section per version, newest first.
Changes go into "Unreleased" as they are made; a release moves them into a
section `X.Y.Z - YYYY-MM-DD` (see `docs/development.md`, "Release"). The release
notes are taken from that section by `ci/notes.sh`.

## Unreleased

- The conversation shows which files a command changed (`sed -i`,
  `cargo fmt`, a script), with a short diff below its output; a click on
  `… N more lines`, or `o`, shows all of it. `/diff` has them too, and
  `sprcode chat` names the files in a line. The model does not get them.
  It uses the copy made for `/undo`, so it needs `git` and is off with
  `[session] undo_commands = false`. Protocol version 26, feature
  `command_changes`.
- `/undo` also puts back the files that commands changed (`sed -i`,
  `cargo fmt`, a script), listed by command. For it, `sprcode` keeps a private
  copy of the workspace, without ignored files and those the model may not
  read, in a Git repository of its own in the state directory (at most 1 GiB
  per workspace; needs `git` 2.29 or later). Your `.git` is never written.
  After a command that switched the branch, its files stay. `[session]
  undo_commands = false` turns it off and keeps no copy. Protocol version 25,
  feature `undo_commands`.
- An "always" answer can be saved: after `a`, `←` / `→` choose this session
  (the default), this workspace or everywhere, and later sessions there do
  not ask. Rules that would allow any command or program are not saved;
  paths only for a workspace. Saved rules live in `permissions.toml` next to
  `config.toml`, which only `sprcode` writes; your `deny` and `ask` rules
  still win. `/permissions` shows every rule in effect with its source and
  removes saved ones (`Delete`); `sprcode permissions [--all] [--json]` and
  `sprcode permissions remove RULE [--everywhere]` do the same on the
  command line, and `sprcode chat NAME always --save workspace RULE` saves
  from a script. `[permissions] saved = false` turns it off. Protocol
  version 24, feature `saved_rules`.
- The sandbox keeps `~/.ssh`, the config and state directories and the
  other hidden places hidden when the workspace holds them, as when it is
  the home directory; before, they were readable and writable there. It
  also hides the config directory in use with `$XDG_CONFIG_HOME` or
  `--config`, not only `~/.config/sprcode`.
- Long conversations no longer fail at the model's context window: near it
  (at 80 %, `[history] compact_at`), and once after a request that is too
  long, the model writes a summary of the work so far, which is sent from
  then on in place of the earlier messages, with your own messages, the
  changed files and the task list as they are. `/compact [HINT]` does it by
  hand in the TUI and in `sprcode chat`. Nothing is deleted: the screen, the
  saved session and export keep every message. The conversation shows
  `conversation shortened: 161k → 24k tokens` (`o` shows the summary), and
  the session list, the status box, `sprcode ls` and `sprcode chat` say that
  a session was shortened. `[history] compact = false` leaves it to
  `/compact`. Protocol version 23, feature `compact`.
- The readme is a short front page with a quick start; the manual is split into
  guides in `docs/`, which the archives and the Debian package include.
- A task list the model did not finish no longer looks stuck: after your next
  message the TUI shows it as one row, `Tasks 2/5 done`, until the model
  updates it, and the model is reminded of the open items.
- `run_command` no longer asks for every command with a `for` loop or a here
  document with a quoted marker (`<<'EOF'`): the commands in the loop, and
  the command that reads the text, are checked by the rules like others. A
  `deny` rule now denies in a loop, where it only asked before. It still asks
  when a shell may run the text of a here document.
- Security: the permission check of `run_command` missed commands in some
  places: in `${X:-$(…)}`, `$((…))` and redirection targets, after `$'` in
  double quotes, and in escaped backticks. A `deny` rule for `rm` did not
  stop them when the rest of the line was allowed. It now sees them, or asks.
- Security: `curl ** | sh` also matches when a loop, `{ }` or `( )` is in the
  pipeline; `f=.env; cat $f` asks; `PATH=./x; ls` needs a rule for `PATH=…`.

- Old tool results are trimmed much later: the default of `[history]
  trim_after` is 600 000 characters instead of 60 000, at most 1.6 per token
  of the model's window. When the files of a task did not fit the old limit,
  the model read them again and again. After trimming, up to 20 answers stay
  whole instead of 2 (`keep_results`), as far as they fit into half of
  `trim_after`. A value in the configuration is used as written.

- Undo (RFC 0045): `/undo [N]` goes back the last turn or the last N, the
  conversation and the files changed by the file tools. It shows a plan
  first, warns about files changed since, stops background commands of those
  turns and puts the message back into the input. The last 20 turns, files
  of at most 8 MiB, 256 MiB per session, 30 days. A permission question says
  when a change cannot be undone. Protocol version 22: the requests
  `undo_plan` and `undo_apply`, the event `undone`. An older `sprcode`
  cannot load a session in which something was undone.
- The file tools can no longer read or change the state directory
  (`$XDG_STATE_HOME/sprcode`), where sessions are saved.

- Security: when `edit_file` or `write_file` changed a private file (`0600`),
  its temporary copy could be read by other local users for a moment. It is
  now created with mode `0600`.

- Releases ship the licence texts of the crates, the Rust standard library,
  musl and the grammars in the binary: `THIRD-PARTY-LICENSES.md` in the
  archives, `/usr/share/doc/sprcode/copyright` in the Debian package. The
  readme says how to install a release.

- Project instructions (RFC 0038): each turn reads the workspace's
  `AGENTS.md` (or `AGENT.md`, `agent.md`, else `CLAUDE.md`) and the user's
  `~/.config/sprcode/AGENTS.md` and puts them into the system prompt,
  before the agent's block. The `read_file` rules apply (`deny` and `ask`
  leave a file out), files are read bounded and cut at 32 000 characters
  or 40 % of the model's window. A notice names the files in use; the
  `instructions` event keeps names, sizes and a hash, never the text.
  `/status` lists them, `/instructions` shows the text the model got with
  hidden characters visible. `[context] instructions = false` turns it
  off, also in a project file. `sprcode commit` reads its agent file the
  same way, now with `CLAUDE.md` and a bounded read. Protocol version 21:
  the `instructions` event and request, `session_status.instructions`,
  feature `instructions`.

- MCP servers (RFC 0057): `[mcp.servers.NAME]` in the user file names a
  program that speaks the Model Context Protocol over standard input and
  output. The background server starts one process per server and
  workspace when a turn starts there (`start = "session"`: with the
  session), lists its tools within limits, calls and cancels them, starts
  it again once after an exit and stops it after 5 minutes without use.
  `sprcode mcp [--json]`, `sprcode mcp restart NAME`, `sprcode mcp stop
  NAME`, and `/mcp`, a third tab of the status box, show and control them.
  A project file may not have `[mcp]`. The tools do not reach the model
  yet (RFC 0054). Protocol version 20: `mcp_status`, `mcp_restart`,
  `mcp_stop`, feature `mcp`.

- A stable protocol for other programs (RFC 0055): a client that says
  `bridge: 1` in its hello no longer has to match `sprcode`'s version.
  Unknown requests and messages are answered with an error instead of
  ending the connection, errors carry a `code`, and questions carry their
  text as plain text (`plain`). Sessions keep their id over a restart,
  events are numbered (`seq`) and `attach` with `since` sends only what was
  missed; `send` takes a `client_id` so a retry is not queued twice;
  `watch` tells a client about every session's state and questions, and
  it can answer them without attaching; sessions take `labels`, and
  `sprcode ls --label` lists them. New: `sprcode server start` and
  `sprcode server socket`. The protocol is now in `spec/protocol.md`, and
  "Writing a client" in the readme shows a session. Protocol version 19.

- Agents are also found in `sprcode`'s own directories:
  `~/.config/sprcode/agents` before OpenCode's user directories, and
  `.sprcode/agents` of the workspace before `.opencode/agents`. Agents of
  the workspace still come after yours and the built-in ones, and may only
  make permissions stricter. This repository brings three of its own:
  `planner`, `builder` and `code-reviewer`.

- The fallbacks to the old name `codeagent` are gone (RFC 0051): nothing
  moves `~/.config/codeagent` and `~/.local/state/codeagent` any more, and
  `.codeagent/` and `CODEAGENT_MODEL`, `CODEAGENT_THEME` and
  `CODEAGENT_LOG` are not read. Upgrading from 1.1 or older: rename them
  yourself (`mv ~/.config/codeagent ~/.config/sprcode`, the same for the
  state directory, `.codeagent/` to `.sprcode/`). A workspace with only
  `.codeagent/`, and the `codeagent:` key of agent files, get a warning
  that they are no longer read, as their rules no longer apply.

## 1.2.1 - 2026-12-08

- Security: `serde_json` 1.0.157 fixes RUSTSEC-2026-0649 (a `RawValue`
  deserialized from a map skipped JSON validation) and RUSTSEC-2026-0650
  (crafted input could overflow the stack past the nesting limit).
  `sprcode` parses provider answers and tool arguments with it.

- The built-in `light` and `dark` themes paint their own background (231
  and 234), so `light` is readable on a dark terminal and `dark` on a light
  one; before, the theme list and all text were barely visible there.
  `terminal` still follows the terminal's colours.

- A clearer session row (RFC 0052): the branch has a git icon (`⎇ main`,
  `git:main` in ASCII, a Nerd Font's glyph with `symbols = "nerd"`); the
  workspace and the model have colours of their own, the theme keys `path`
  and `model` (bold with `NO_COLOR`); the context shows its share,
  `12.3k/200k 6%`, in the warning colour from 80 % and the error colour
  from 95 %; the position reads `session 1/3`; the session's name is left
  out when it is the workspace's last directory; a narrow terminal
  shortens the path to `~/w/r/sprcode` before leaving it out. When the
  server runs as another OS user than the TUI, the row starts with that
  user's name, `root:~/ws/project` (`[tui] user = false` hides it).

- The GitLab pipeline behaves as the GitHub pipelines (RFC 0053): the
  GitLab release links the runner's provenance files next to its files,
  and has the macOS archives when a macOS runner is set
  (`SPRCODE_MACOS_RUNNER`).

## 1.2.0 - 2026-12-06

- `codeagent` is now `sprcode` (RFC 0051): the command, the crate, the
  Debian package (it replaces `codeagent`), the release files and the
  GitHub repository `smolkov/sprcode`. The directories are
  `~/.config/sprcode` and `~/.local/state/sprcode`, the log `sprcode.log`,
  the project directory `.sprcode/`, the variables `SPRCODE_MODEL`,
  `SPRCODE_THEME`, `SPRCODE_LOG` and `SPRCODE_TMP`, the agent file key
  `sprcode:`. On its first start `sprcode` moves `~/.config/codeagent` and
  `~/.local/state/codeagent`; stop the old server first (`codeagent server
  stop`). `.codeagent/`, `CODEAGENT_MODEL`, `CODEAGENT_THEME`,
  `CODEAGENT_LOG` and `codeagent:` are still read, with a warning, until
  the next release.

- Fewer tokens: `sprcode run --report` ends the work with the valid
  `report` call and sends no request for a closing answer nobody reads.
  The system prompt asks the model to make tool calls that do not depend
  on each other in one answer. The run report's `usage` has
  `cache_write_tokens`, and the text header shows `(cached …, written …)`.

- Git in the session row (RFC 0050): the row shows the workspace's branch,
  how far it is ahead of and behind its upstream, and a merge, rebase,
  cherry-pick, revert or bisect in progress: `main ↑2 ↓1`, `main (rebase)`,
  `@a1b2c3d`. The server reads it with `git` calls that do not scan the
  work tree, write nothing and run no program from the repository's
  configuration; after the session's file changes and commands, at the end
  of a turn and every 10 s while a client is attached. `/status` has a Git
  section; `sprcode ls` and `/sessions` have a git column, `ls --json` a
  `git` object. `[tui] git = false` turns it off; a project file may do so
  too. The protocol version stays the same.

## 1.1.0 - 2026-12-03

- Agents (RFC 0036): a session runs an agent, a role with its own
  instructions, model, temperature, step limit and permission rules.
  OpenCode's agent files work unchanged (`~/.config/opencode/agents`,
  `.opencode/agents`, `[agents] dirs`); `build` (the default) and `plan`
  (reads and plans, writes nothing) are built in. `/agent` opens a box with
  the agents and, on its Running tab, every running session with its agent
  and what it does now; `/agent NAME` and `Shift-Tab` in the input switch.
  `codeagent agents` lists them; `new`, `run` and `chat` take `--agent`;
  `[agents] default` picks the agent of new sessions. Only agents from your
  own directories may allow more than the config files; a repository's
  agents and those of imported sessions only tighten, and a repository
  cannot replace `build` or one of your agents. The session row and the
  session list show the agent, and `codeagent ls` has an `AGENT` column.
  Protocol version 17.
- `pin-project-lite` 0.2.17 was yanked from crates.io; updated to 0.2.19,
  so the dependency audit passes again.
- Pipelines (RFC 0049): a release is built only from a commit of `main`;
  `cargo publish` no longer compiles while it holds the crates.io token;
  the live tests are built without the provider keys and run without
  cargo; checkouts drop the job token; GitLab release builds use no cache.
  `ci/workflows.sh` (part of `ci/check.sh`) keeps the pipeline files so,
  and `ci/settings.sh` checks the GitHub settings that guard a release.
- `codeagent skills` and `/skills` in `codeagent chat` remove escape
  sequences from skill names and descriptions (security review of
  RFC 0036).
- The spec of `codeagent chat` moved to `spec/command-chat.md`.
- A busy provider is retried longer: rate limits and overload wait 5, 10,
  20 s between retries instead of 1, 2, 4 s, and the last error says to
  try again later or raise `max_retries`. Mistral's error answers read as
  text (`HTTP 429: Not enough capacity available … (backend_out_of_capacity)`)
  instead of raw JSON, and "no capacity" counts as overload, not as a rate
  limit.

## 1.0.1 - 2026-11-18

- 1.0.0 was tagged but never released: a test of the sandbox settings
  failed on macOS, where the sandbox is not available by design. 1.0.1
  holds all changes below, with that test fixed.
- Dependency advisories (RFC 0037): the RustSec audit runs on every push,
  daily, and before every release, which now waits for it; `ci/audit.sh`
  runs it locally and fails on ignored advisories past their review date.
  Release binaries carry their dependency list, so `cargo audit bin` can
  check an installed `codeagent`.

- Security (RFC 0035), from a second review; the threat model is
  `spec/security.md`:
  - Plain output (`run`, `chat`) removes escape sequences from model and
    tool text, so it cannot write the clipboard or overwrite a question;
    questions show hidden characters (`⟨U+202E⟩`), also in the TUI.
  - `codeagent import` leaves out the session rules of the file and says
    which. Protocol version 11.
  - Commands and language servers get no provider keys;
    `[run_command] keep_env` keeps one.
  - Provider requests do not follow redirects.
  - Built-in rules: `.git/` is not written by file tools or redirections;
    options that run commands (`find -exec`, `git -c`, `rg --pre`, …) ask.
  - A user file with `api_key` that others can read gives a warning.
  - Opt-in sandbox for commands on Linux with `bwrap`: `[sandbox]`.

- Gemini provider (RFC 0032): `api = "gemini"` talks to Google's Gemini
  API directly, with tool calls (their thought signatures are kept with
  the session and sent back), images, and the API's own caching. Tool
  calls of another model earlier in a session go to Gemini as text. The
  example config has `gemini/flash` (`gemini-3.8-flash`) and
  `gemini/hydrogen` (`gemini-4-hydrogen`).

- Images in messages (RFC 0034): `Ctrl-V` (or `Alt-V`) pastes a screenshot
  from the clipboard as `[Image #1]` at the cursor, a dropped image file
  and `/image PATH` add one too; text goes around them. Models with the new
  model key `images` (default on for `anthropic`) see them. Sessions keep
  the images in `images/`; export and import carry them. Protocol version 10.
  A model that refuses an image (`HTTP 400 … Image input is not enabled`)
  no longer breaks the session: the error says to set `images = false`,
  and later turns send the image as a text note.

- Ten more bundled themes, each with matching syntax colours (RFC 0031):
  `emacs`, `flexoki-dark`, `flexoki-light`, `material-oceanic`, `monokai`,
  `nightfox`, `one-light`, `solarized-dark`, `textual-dark` and
  `tokyo-night`. A theme's `code` key takes the new names too.

## 0.8.0 - 2026-11-16

- Secrets are hidden from the model (RFC 0030): API keys, tokens,
  passwords and private keys in messages, file contents, command output,
  the prompt and the commit diff become placeholders like `[secret:
  github token #81c0]`. File edits keep the real values; commands never
  get them. Tool lines, the status view and run reports count them.
  `[secrets]` sets it up.

## 0.6.0 - 2026-11-16

- Fewer tokens, same answers (RFC 0028):
  - The requests of a turn start the same (tools and system prompt are
    fixed for the turn; a change of skills applies from the next turn),
    and `anthropic` requests are marked for the prompt cache. Turn it off
    with `cache = false` in a provider's table.
  - Cached input is counted on its own: `/usage`, `/status`, `/stats`,
    `codeagent ls --json` (`cache_read_tokens`) and run reports show it.
  - Old tool results go to the model as one-line placeholders, in steps
    so the cache keeps working (RFC 0008); `[history]` sets
    `trim_results`, `keep_results`, `min_chars` and `trim_after`. The TUI
    and the saved session keep every result.
  - Command output reaches the model without colour codes, redrawn
    progress lines and long runs of the same line.
  - A repeated `read_file` of an unchanged file points to the earlier
    result.
  - `ci/bench.sh` runs fixed tasks against a model and prints tokens and
    success per run (`bench/`).
- A scratch directory for each session (RFC 0029), in the runtime
  directory with mode `0700`: the file tools use it without asking,
  commands get it as `TMPDIR` and `CODEAGENT_TMP`, and the system prompt
  names it. It is deleted with the session; `codeagent run` deletes it at
  the end unless `--keep-tmp` is given. Shown as `scratch` in the status
  view, as `tmp` in `codeagent ls --json`, and under `scratch` in run
  reports. `[session] scratch = false` turns it off.
- The TUI draws Markdown tables as aligned columns, with cells that wrap
  to fit the screen; before, a table showed as one run-on line.

## 0.5.0 - 2026-11-15

- `clai` is now `codeagent`: the command, the crate, the Debian package and
  the release files. The variables are `CODEAGENT_MODEL`, `CODEAGENT_THEME`
  and `CODEAGENT_LOG`; the directories `~/.config/codeagent` and
  `~/.local/state/codeagent`, the log `codeagent.log`. On its first start
  `codeagent` moves `~/.config/clai` and `~/.local/state/clai` to the new
  names, with a note; stop a running `clai` server first (`clai server
  stop`). Project files move from `.clai/` to `.codeagent/` by hand.

## 0.4.0 - 2026-11-15

- Reports (RFC 0027): `clai run --report` prints a report instead of the
  last answer, as Markdown or with `--report=json` as JSON: the status,
  summary, findings and follow-ups the model hands in with the new
  `report` tool, and the changed files, commands, files read and every
  tool call of the run. `clai run` without words reads the task from a
  pipe, without `-`.
- Startup (RFC 0026): the environment is read once; every workspace is
  used with links resolved; only the server and `clai run` warn about a
  log they cannot open; each log line names its process (`server[4242]`).
- Syntax colours: in `atom-one-dark`, `nord` and `gruvbox-dark`, `let`,
  `struct` and the like have the keyword colour, not the type colour; in
  `ansi`, `struct`, `enum`, `impl` and `class` do, like `fn`. In all four,
  type names (`struct P`, `enum E`) have the type colour; they had none.
- Boxes at the bottom (RFC 0024): the model picker, session list, skills,
  status, language servers, themes and help open in the place of the
  input, at the full width, with the conversation above; the settings
  take the whole screen.

## 0.3.1 - 2026-11-14

The release of 0.3.0 did not complete: the arm64 Debian package failed its
lintian check. 0.3.0 and 0.2.1 were not published, so this release also
brings the changes of 0.3.0 (skills) and 0.2.1 below.

- Debian package for arm64: lintian override for the static binary.
- A server that stops no longer sets the time of the last change of every
  session: `clai -c` and the ages in the session list stay right after a
  restart.
- `clai -c` / `--continue` (RFC 0025): continue the last session of the
  current directory, or start one; also `clai chat -c` and
  `clai send -c MESSAGE`.

## 0.3.0 - 2026-11-14

- Skills (RFC 0023): `SKILL.md` directories of OpenCode, Claude Code and
  `.agents`, also in subdirectories (`synced/<id>/<skill>/`), and
  `[skills] dirs`; `clai skills [--json]`; `/skills` box and
  `/skills NAME` in the TUI, `/skills` in `clai chat`, `--skill` for
  `clai run` and `clai new`. An active skill's instructions go into the
  system prompt and its directory is readable. Protocol 9: restart the
  server after the update (`clai server stop`).

## 0.2.1 - 2026-11-14

The same code as 0.2.0, whose release did not complete: four tests failed
on macOS.

- Tests: paths compared resolved, as macOS links `/etc` and the temporary
  directory; `pbcopy` expected on macOS.

## 0.2.0 - 2026-11-13

First published release; the same code as 0.1.0, whose release did not
complete. See 0.1.0 for the features.

## 0.1.0 - 2026-11-13

First release.

- `clai`, `clai new`, `clai attach`: sessions with the TUI, in a background
  server; saved and resumed.
- `clai run`: one task without the TUI.
- `clai ls`, `send`, `chat`, `kill`, `export`, `import`, `server`, `models`,
  `commit`, `completion`.
- Tools behind permission rules: read, list, search, edit and write files,
  run commands, ask the user.
- Language servers (`lsp` tool, `[lsp]`, `/lsp`): definitions, references,
  types, callers, symbols and errors; errors added after edits. Starting a
  server asks.
- Providers: `anthropic` and `openai-compatible`.
- Themes, settings, syntax highlighting, status and statistics views.
- Model picker with context windows; `Space` makes a model the default,
  `/model NAME --default`, `clai models --set-default`.
- Conversation layout: short tool names, `●` before answers, clicks on
  tool calls, questions from the model at the bottom.
- Static Linux binaries (x86_64, aarch64), macOS binaries, Debian
  packages.

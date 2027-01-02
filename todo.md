# Todo

Milestones and their order: the "Next milestones" part below.

## Foundation

- [x] `Cargo.toml`: dependencies, never-crash lints, release profile.
- [x] Error type with exit codes.
- [x] Command-line parsing of all commands in `spec/command.md`; unbuilt
      commands exit `1` with "not implemented yet".
- [x] Logging to `$XDG_STATE_HOME/sprcode/sprcode.log`, level from `SPRCODE_LOG`.
- [x] Unit tests for parsing, integration tests for exit codes and output.
- [x] `readme.md`, `todo.md`.
- [x] Static musl build check (RFC 0020, `ci/build.sh`).

## Configuration

- [x] Load user file, project file, `SPRCODE_MODEL` / `SPRCODE_THEME`; precedence.
- [x] Validation with file:line errors; project-file restrictions.
- [x] Permissions loading and merging.
- [x] `[tui]` and `[themes]` validation (colours used by the TUI later).
- [x] Model references with short form.
- [x] API keys from env or `api_key_cmd`, never shown.
- [x] `sprcode models`, `--json`.
- [x] Reload on file change (done in Server and sessions).
- [x] Glob syntax check of rule patterns (done in Tools and permissions).
- [x] `[permissions.allow|ask|deny]` tables, `[[permissions.rules]]`,
      `extra_dirs` tables (done in Tools and permissions).
- [x] Limit keys `[limits]` (done in Agent loop).

## Shell completion

- [x] `sprcode completion [SHELL]` with dynamic completion (`COMPLETE=<shell>`).
- [x] `--model` completes configured models; paths for `--config`, `-C`, `DIR`.
- [x] Session names for `attach`, `kill`, `send`, `chat` (Server and sessions).

## Providers

- [x] Shared types, `Provider` trait, `from_config`.
- [x] SSE parser.
- [x] `anthropic` and `openai-compatible` adapters.
- [x] `gemini` adapter, with thought signatures on tool calls (RFC 0032).
- [ ] Gemini: a session by hand with a real key over several tool rounds
      (`GEMINI_API_KEY=… cargo test --test live gemini -- --ignored`, then
      `gemini/flash` in the TUI).
- [x] Retries with backoff before the first event, timeouts, cancellation.
- [x] `fake` provider for agent-loop tests.
- [x] Live tests (`cargo test --test live -- --ignored`).
- [x] Static musl build check (RFC 0020, `ci/build.sh`).

## Tools and permissions

- [x] Rule loading with sources (file:line), groups, detailed rules,
      `except`, `message`, read-only `extra_dirs`.
- [x] Path resolution (links, `..`, dangling links) and the workspace boundary.
- [x] Path patterns; command patterns with wrappers, assignments, `**`,
      pipelines; shell parser for parts, substitutions, redirections.
- [x] Checking order, decisions with reasons, denial texts.
- [x] Session rules and proposals for "always"; `accept_rules`.
- [x] The six tools with question details, result size limits.
- [x] `run_command`: process group, timeout, cancellation, background
      processes stopped.
- [x] Questions and answers as data, checked by the loop (Agent loop).
- [x] Questions on the wire (Server and sessions).
- [x] The TUI prompt (done in TUI core).

## Agent loop

- [x] `[limits]`: `max_requests`, `max_tool_calls`; project file only lowers.
- [x] `Agent::run_turn`: requests, streaming, tool calls in order, results
      in one message, every call with one result.
- [x] Permission and limit questions through `Asker`; answers checked,
      wrong ones rejected; `PolicyAsker` for `sprcode run`.
- [x] Stop reasons, empty answers, cut tool calls.
- [x] Cancellation while streaming, waiting, running; provider errors,
      `ContextTooLong`.
- [x] Session events (serde), live `run_command` output.
- [x] System prompt with workspace, extra dirs, platform, date.
- [x] Model change during a turn (Server and sessions).
- [x] Deserializing questions and events in clients (Server and sessions).

## One-shot mode

- [x] `sprcode run`, `sprcode TASK...`: task words or `-` from stdin, `-C`,
      `--model`, `--yes`, `--no-ask`.
- [x] Final answer on stdout; tool lines, model text, notices and errors
      on stderr; `tui.symbols`.
- [x] Questions on the terminal (`LineAsker`); policies without one.
- [x] Exit codes; `Ctrl-C` (130), `SIGTERM` and `SIGHUP` cancel the turn.
- [x] End-to-end tests against a local `openai-compatible` server.
- [x] Colour and the `v` pager in question text (done in `sprcode chat`).
- [ ] An end-to-end test of terminal questions through a pseudo-terminal.
- [x] `--report` ends with the `report` call; no closing request.
- [x] `cache_write_tokens` in the run report's `usage`.
- [ ] Measure the token use again against `claude -p` (without
      `--report`, and with it).

## Server and sessions

- [x] Protocol: one JSON message per line, `hello` with the version,
      requests and responses, events with `replay`, notices.
- [x] Server: socket in a `0700` runtime directory, lock against a second
      server, start on demand, idle exit after 60 s, `stop`, `status`.
- [x] Session actor: state, message queue, event log replayed on attach,
      questions to answering clients, first answer counts, `kill`,
      `rename`, `set_model`; a failed session ends alone.
- [x] Configuration reload (polled every 2 s), notices to clients.
- [x] `sprcode new -d`, `ls`, `kill`, `send`, `chat` (interactive, `--list`,
      script form), `server`, `server stop`, `server status`.
- [x] Tests: in-process server with scripted providers; the commands as
      processes against a local model server.
- [x] `sprcode chat [NAME]`: conversation in the terminal (new session or
      attach, history on attach, streamed text, inline questions,
      `/` commands, `Ctrl-C` cancel, `Ctrl-D` detach); the old mode is
      `sprcode chat --questions`.
- [ ] Line editing with history in `sprcode chat` (e.g. `rustyline`).
- [x] `sprcode`, `sprcode new` and `sprcode attach` with the TUI (done in TUI core).
- [ ] An end-to-end test of `sprcode chat` through a pseudo-terminal (colour,
      pager).

## Session persistence

- [x] Store: `session.json`, `history.jsonl`, `events.jsonl`, modes
      `0700`/`0600`, format version, cut last line, repair of an open turn.
- [x] History journal and restore in the agent; allow rules kept.
- [x] Saved state in the server: lazy resume, `kill` deletes, `stop` and
      idle exit keep sessions; a failed session becomes saved.
- [x] `sprcode export`, `sprcode import`, `sprcode chat NAME --model`; protocol 2.
- [x] Tests: store, in-process restarts, binary resume.
- [ ] Bound the event log (in memory and on disk) for very long sessions.

## TUI core

- [x] Terminal setup and restore: panic hook, `SIGTERM`, `SIGHUP`, `Guard`.
- [x] `client::Connection`: reader and writer tasks, responses by id.
- [x] `App::update` and effects; entries from events; replay before the first
      frame; header and status line; `1/3 ●1` from `list` every 2 s.
- [x] Markdown, per-entry line cache, visible slice, follow mode, mouse wheel.
- [x] Input editor: multi-line, line keys, history, paste, `//`, queued mark.
- [x] Tool details: diffs, cut output, selection, symbols, `NO_COLOR`.
- [x] Permission and limit prompts; rejected answers; answered elsewhere.
- [x] Cancel, double `Ctrl-C`, `Ctrl-D`, session ended, reconnect for 10 s.
- [x] `/help`, `/detach`, `/quit`, `/model ARG`, `/rename`, `/kill`.
- [x] `sprcode`, `sprcode new`, `sprcode attach`; exit codes and the detach line.
- [ ] Manual run in kitty or foot (`Shift-Enter`, mouse); RFC 0001 and 0002
      are marked `done` already.
- [ ] A pseudo-terminal end-to-end test in the test suite (start, `Ctrl-D`,
      detach line, session still in `sprcode ls`).
- [ ] Measure the full replay on a long session; paged loading if too slow.
- [ ] `Ctrl-Z` suspends (restore, `SIGTSTP`, set up again on `SIGCONT`).

## Session improvements

- [x] Token totals: counted, saved, summed from the log on resume; the TUI
      session row, `/usage` in `sprcode chat`, `sprcode ls --json`.
- [x] Model change: `from` in `model_changed`, right notice on replay, saved
      sessions logged, no notice for the same model.
- [x] `models` request, protocol 3; the TUI takes context windows from it.
- [x] Model picker: `Ctrl-O`, `/model`, filter, marks.
- [x] Make a model the default from the picker (`Space` tick), `/model NAME
      --default`, `sprcode models --set-default` (RFC 0021).
- [ ] The TUI asks for the server's models only on opening the picker and after a
      reload, as RFC 0003 says, so a TUI with another `--config` has its own
      windows until then. Decide whether to ask at start and after a reconnect.

## Command list

- [x] `/` in the empty input opens the list; search, `Up` / `Down`, `Tab`,
      `Enter`, `Esc`; one table for the list and `/help` (RFC 0004).
- [x] Argument completion: `/model` offers models, `/attach` session names
      (RFC 0005).
- [ ] Commands marked `later version`: `/clear`, `/commit`.
- [x] `/permissions` box, saved "always" answers (`permissions.toml`),
      `sprcode permissions`, `sprcode chat --save` (RFC 0064).
      Each box they open keeps the rule that a box has a command.

## Session switching

- [x] TUI: switching on a new connection, view state per session, `/attach`,
      `Ctrl-N` / `Ctrl-P` (RFC 0005).
- [x] Session list: `Ctrl-S`, `/sessions`; `Enter`, `n`, `r`, `k`, `Esc`; opens
      when the attached session ended.
- [x] New session: `/new [NAME]` and `n` with the model picker on
      `default_model`.
- [x] `sprcode attach` without a name and several sessions opens the list.
- [x] `sprcode chat`: `/sessions`, `/attach NAME`, `/new [NAME] [MODEL]`, `/models`.
- [ ] A pseudo-terminal test of switching in the real TUI (part of the TUI
      core pseudo-terminal test above).

## Settings and themes

- [x] Themes drawn: `terminal`, `dark`, `light`, custom; `background`; the
      256-colour fallback (RFC 0006).
- [x] Theme files in `themes/` next to the user file; bundled `atom-one-dark`,
      `nord`, `gruvbox-dark`, `solarized-light`.
- [x] Ten more bundled themes with their syntax colours (RFC 0031).
- [x] Images in the input: `Ctrl-V`, dropped files, `/image` (RFC 0034).
- [x] A model that refuses images no longer makes every later turn of the
  session fail; the error names the `images` key.
- [ ] Try `Ctrl-V` by hand on Wayland, X11 and macOS (RFC 0034).
- [x] `[tui]` applied live: from `/settings`, `/theme` and `config_reloaded`.
- [x] Saving `[tui]` into the user file with `toml_edit`: comments kept,
      checked, atomic, refused when the file changed.
- [x] `/theme [NAME]` with the theme list; `/settings` with the settings box.
- [x] Syntax highlighting (`syntax_highlight`, a theme's `code` key): RFC 0017.
- [ ] Look at the `dark` and `light` palettes in a real terminal (RFC 0006,
      open question 10).

## Status view

- [x] Times in `events.jsonl` (`at`), statistics counted from the log, also for
      a saved session (RFC 0007).
- [x] `retry` event and notice.
- [x] `session_status` request, protocol 4.
- [x] `/status [NAME]` in the TUI (live, scrollable) and in `sprcode chat`.

## Syntax highlighting (RFC 0017)

- [x] `syntect` with `fancy-regex`; grammars loaded in the background;
      cache; incremental while streaming; limits.
- [x] Syntax themes: `code` checked, defaults per theme, `ansi` on 16
      colours, bundled themes name one.
- [x] Code blocks, diffs (old and new side apart), new files, commands.
- [x] TOML, TypeScript and other grammars (`two-face`; RFC 0060).
- [x] `sprcode chat` and `sprcode run`: highlighted diffs and code blocks
      (RFC 0060).
- [x] Packages ship `licenses/grammars.md` (the grammar licences, RFC
      0060): `ci/package.sh`, the Debian package.
- [ ] Look at the colours in a real terminal, each bundled theme.

## Language server tools (RFC 0019)

- [x] Transport and one server: framing, JSON-RPC, a server process with
      initialize, progress, diagnostics, server requests, stop; open files
      in sync; positions in UTF-8 and UTF-16.
- [x] Configuration and pool: `[lsp]`, built-in servers, roots, shared
      servers, idle stop, crash restart.
- [x] The `lsp` tool, the start question, protocol `8`.
- [x] Diagnostics after `edit_file` and `write_file`.
- [x] Clients: tool lines, the start prompt, `/lsp`.
- [x] Spec, readme and a live test with rust-analyzer.
- [ ] Run the live test with rust-analyzer installed
      (`cargo test --test live rust_analyzer -- --ignored`).

## Copy text and see tool details (RFC 0016)

- [x] Clipboard: OSC 52 and `wl-copy` / `xclip` / `xsel` / `pbcopy`,
      `tui.clipboard`.
- [x] `y`, `Y`, `/copy [N|code]`, `Ctrl-Y`; a copied edit applies with
      `git apply`.
- [x] Previews of finished edits, writes, commands and errors; live command
      output; `tui.tool_preview`, `expand_tool_calls` deprecated.
- [x] `tool_call` events carry the call's details once.
- [x] Click on a call, `Ctrl-T`.
- [x] Details view: `o`, search, wrap, copy; `/diff`.
- [x] Mouse selection in the conversation and the details view, double and
      triple click.
- [ ] Check the selection and OSC 52 in a real terminal (kitty, foot, tmux).
- [ ] `e` in the details view: open in `$PAGER` (RFC 0016, alternatives).

## Global statistics (RFC 0014)

- [x] `usage` events carry the model.
- [x] Counting per model and per day, cached per log; `global_stats`,
      protocol 7.
- [x] Status box tabs; `/stats [7d|30d|all]` with Totals, Models and the
      chart of tokens per day.
- [x] `/stats` in `sprcode chat`.
- [ ] Keep the tokens of deleted sessions (RFC 0014, open question 1).

## Security hardening (RFC 0010)

- [x] Log file `0600`, state directory `0700`, narrowed on start.
- [x] Built-in deny rules for secret files, `builtin_except`.
- [x] Allowed commands that name a file denied for reading ask; protocol 5.
- [x] System prompt: tool output is data; denied files are not reached
      another way.

## Reports from sprcode run (RFC 0027)

- [x] `report` tool, offered only with `--report`; checked arguments.
- [x] `sprcode run --report[=text|json]`: facts and tool calls from the
      events, a second request when no report came, exit codes.
- [x] `sprcode run` reads the task from a pipe without `-`.
- [ ] Try `--report` with real models (Anthropic, OpenAI, a local one):
      do they call `report` without the second request?
- [ ] `--save` to keep the run as a saved session (RFC 0027, open question).

## Startup (RFC 0026)

- [x] `Startup` and `Paths` read once in `main`; every command through its
      `Context`; `ci/env-check.sh` keeps the environment in one place.
- [x] Log lines with role and pid; no warning for clients.

## Boxes at the bottom (RFC 0024)

- [x] Every box at the bottom, full width, over the input; settings on the
      whole screen with wrapped help; the wheel scrolls the status box.
- [ ] Scroll the help when it is taller than the box.
- [ ] Look at every box in a real terminal, also small and wide ones.

## Continue the last session (RFC 0025)

- [x] `sprcode -c`, `sprcode chat -c`: the last session of the directory, or a
      new one with a note; `sprcode send -c`: fails without one.

## Agents (RFC 0036)

- [x] Shared frontmatter reader for skills and agents: nested tables,
      lists, the wider closing line (step 1).
- [x] Agent files: finding, keys, permissions, trust by real path, the
      built-in `build` and `plan`, `[agents]` (step 2). The workspace's
      agents are searched last (security review, finding 1).
- [x] `sprcode skills` and `/skills` in `sprcode chat` clean text for
      the terminal (security review, finding 2).
- [x] Agents in the session: prompt, model, temperature, steps, tools,
      rules; `agents`, `set_agent`, `agent_changed`; protocol 17 (step 3).
- [x] Command line: `sprcode agents`, `--agent`, `/agent` in `chat`,
      the `ls` column (step 4).
- [x] TUI: the Agents tab, `/agent`, status row, `Shift-Tab` (step 5).
- [x] TUI: the Running tab and the session list column; `/agents running`
      in `sprcode chat` (step 6).
- [ ] Prices of models, for a `COST` column on the Running tab.
- [x] `sprcode`'s own agent directories: `~/.config/sprcode/agents` and
      `.sprcode/agents`, each before OpenCode's; `planner`, `builder` and
      `code-reviewer` for this repository in `.sprcode/agents/`.
- [ ] Subagents (`mode: subagent`): RFC 0058.
- [ ] Claude Code agent files (`.claude/agents/`): not read yet.
- [x] Docs (step 7).

## Skills (RFC 0023)

- [x] `SKILL.md` format and checks; seven default directories and
      `[skills] dirs`, priority and shadowing; `sprcode skills [--json]`.
- [x] Active skills per session: prompt section, read-only directories,
      `skills_changed` in the log, kept text on resume; protocol 9.
- [x] TUI `/skills` box and `/skills NAME`, value list, status box line.
- [x] `/skills` in `sprcode chat`; `sprcode run --skill`, `sprcode new --skill`.
- [x] `sprcode`'s own directories: `.sprcode/skills` and
      `~/.config/sprcode/skills`, first in their groups.
- [ ] Tab completion of skill names for `--skill`.
- [ ] Try the box with real skill directories of OpenCode and Claude Code.

## Conversation layout (RFC 0022)

- [x] Short tool names in the TUI; rules and config keep the real names.
- [x] `●` before answers, two columns of indent; left out when copying.
- [x] Click: short view or closed; double click: whole result or closed.
- [x] A question from the model at the bottom, in the place of the input.
- [ ] Check clicks, double clicks and the question in a real terminal
      (RFC 0022, "Testing").

## Questions from the model (RFC 0012)

- [x] `ask_user` tool: checks, result texts; offered only when someone can
      answer; `[permissions] ask_user`; protocol 6.
- [x] Question kind `ask_user` with `reply`, `decline`, `cancel`, checked by
      the server; counted in `/status`.
- [x] Text dialog in `sprcode chat` (also `--questions`, `decline` in the
      script form) and `sprcode run` on a terminal.
- [x] TUI question box: options, ticks, typed text, review page, skip.
- [ ] Keep what was chosen in the box when switching sessions and back.
- [ ] The question hides context and typed text on small or long
      questions: RFC 0018 (draft); its width and keys-line parts came with
      RFC 0022.

## Session list: delete, marks and filter (RFC 0011)

- [x] `SessionInfo` carries `updated` and `turns`; old messages still read.
- [x] `d`, `Del` delete after a question that says what is lost; `j` / `k` move;
      `/delete` as alias of `/kill`; `USED` column.
- [x] Marks: `Space`, `a`; one question for all marked; a result line once
      all `kill`s are answered.
- [x] Filter: `/` with text and time words (`>7d`, `<1h`).
- [ ] `sprcode ls`: `USED` instead of `AGE` too (RFC 0011, open question 3).

## Activity line (RFC 0015)

- [x] 120 ms frame tick while the session works; tool call spinners use it.
- [x] Activity line above the input: verb or tool, time, output tokens,
      `Esc cancel`; cut to fit; hidden below 14 rows and while a prompt is
      open; stalled colour after 30 s.
- [x] Start time of a running turn from `session_status` after an attach.
- [x] `tui.activity` (`playful`, `plain`, `off`), in `/settings`.
- [ ] `sprcode chat`: a spinner before the first text (RFC 0015, out of scope).
- [ ] Custom verb lists, `tui.activity_words` (RFC 0015, open question 3).

## Commit messages (RFC 0013)

- [x] `sprcode commit`: staged changes only, from the repository of `DIR`;
      `--staged` removed.
- [x] Git without programs from the repository's config; size budget;
      protected files named only.
- [x] Agent file (`AGENTS.md`, `AGENT.md`, `agent.md`) at the root; recent
      subjects; `--hint`; `[commit] model` and `trailer`.
- [x] One request without tools; cleaned message on standard output.
- [x] `-a` / `--all`: also unstaged changes of tracked files, as
      `git commit -a`.
- [ ] TUI `/commit` dialog (`spec/tui.md`, "Commit").

## Refactoring

- [x] A: `Choice::name`, `text::ansi`, `text::Terminal`, `sync::lock`,
      `Error::io`, `runtime` (no behaviour change).
- [x] B, the part in RFC 0003: session registry type, `Meta::info`, question
      state machine in the session.
- [x] B, the agent split (RFC 0044): the loop in `src/turn/` (`Runner`),
      events and questions in `src/events/`, `clock`, files by topic.
- [ ] B, the rest: shared chat answering, `paths`, `signals`.
- [x] The command layer (RFC 0009): `Execute` and one dispatch, `Context`,
      `command::common`, `text::sessions`, `output::note` and `columns`,
      `sprcode run` in named parts.
- [ ] C: shared test tools (model server, `Env`, fake provider), split
      server tests.
- [ ] D (to decide): split `SessionEvent`, typed store errors, one text
      renderer.

## Flaky tests

Seen while preparing release 1.2.1: each fails now and then when the whole
suite runs in parallel, and passes alone.

- [ ] `tui::highlight::tests::a_growing_text_goes_on_from_where_it_stopped`
      (`src/tui/highlight.rs`): the highlight counter is shared with the
      tests that run at the same time; it went past its limit (77, limit
      under 70).
- [ ] `tui::clipboard::tests::x11_and_a_slow_program`
      (`src/tui/clipboard.rs`): `xclip: Text file busy (os error 26)`, the
      fake program is run while another test's child process still holds
      it open for writing.
- [ ] `git::tests::a_slow_git_times_out` (`src/git/tests.rs`): the same
      `Text file busy` with its fake `git`; seen on 2027-01-01.
- [ ] `server::tests::bridge::questions_carry_their_plain_text_but_the_log_does_not`
      (`src/server/tests/bridge.rs`): `nothing from the server in time`, once
      on 2027-01-01 with three suites at the same time.

## Next milestones

- [ ] TUI sessions and settings: the rest (syntax highlighting; a server notice
      for session state changes, a new protocol version, in place of polling
      `list`)
- [ ] Commit: the TUI `/commit` dialog (`sprcode commit` is built, RFC 0013)
- [ ] Context management: trimming of old tool results is built (RFC 0008,
      in steps by RFC 0028); the rest needs `spec/context.md`
  - [x] Project instructions: `AGENTS.md` and a user file in the system
        prompt, `/instructions`, `[context] instructions` (RFC 0038)
  - [ ] Project instructions in the prompt of subagents (with RFC 0058)
  - [ ] `AGENTS.md` of subdirectories (RFC 0038, open question)
  - [x] History size: shortening the history when it outgrows the window,
        by itself, after `ContextTooLong` and with `/compact` (RFC 0062)
  - [ ] History size: `ci/bench.sh` with a small `context_window`, before
        and after compaction (RFC 0062, step 5; needs a key)
- [ ] API keys in the keyring: `sprcode key set PROVIDER`,
      `api_key_keyring` (RFC 0068, draft)
- [ ] The sandbox lets commands reach the D-Bus session, and with it the
      user's keyring, also with `network = false` (RFC 0068, step 1)
- [x] Changes by commands: a short diff below a `run_command` call that
      changed files (RFC 0065)
- [x] Undo for commands: `/undo` puts back what `run_command` changed, with
      a Git repository apart from the user's (RFC 0066)
- [x] Turn tools off: `[tools] disabled` leaves tools out of every request,
      for fewer input tokens (RFC 0067)
- [x] Fewer tokens (RFC 0028): cached input counted, stable prefix and
      Anthropic prompt cache, trimming in steps, clean command output,
      unchanged re-reads, `ci/bench.sh`
- [ ] Token bench baseline: run `ci/bench.sh` on one Anthropic and one local
      model, write the sums into `bench/readme.md` (needs a key)
- [x] Scratch directory per session (RFC 0029): `TMPDIR`, built-in allow
      rule, `--keep-tmp`, `[session] scratch`
- [x] Hide secrets from the model (RFC 0030): placeholders for keys
      in messages, results and prompts; values put back in file edits
- [x] Language server tools: `lsp` tool, `[lsp]`, diagnostics after edits
      (RFC 0019; see its section)
- [ ] Release (RFC 0020): scripts, pipelines, Debian packages and crate
      metadata are built; left to do on the forges:
  - [x] First push: `ci.yml` green, releases on GitHub.
  - [ ] `.gitlab-ci.yml` green on the GitLab server (with RFC 0053).
  - [x] Licence texts of everything linked in, in the archives and the
        Debian package (`ci/licenses.sh`).
  - [ ] Pre-release tag `-rc.1` of the next version: release on both forges, aarch64 and
        macOS files tried on real machines; then delete it.
  - [x] First crates.io publish by hand; the `crates-io` environment.
  - [ ] Trusted publishing: add the publisher on crates.io, set
        `CRATES_IO` to `true`; the next release publishes from the pipeline
        (1.2.0 and 1.2.1 were published by hand).

- [x] Rename to sprcode: crate, binary, paths, variables, releases;
      one-time move of user data, old names read for one release
      (RFC 0051; before RFC 0039)
  - [x] Rename the GitHub repository to `smolkov/sprcode`;
        `git remote set-url origin`.
  - [ ] Check that the GitLab project is renamed.
  - [x] Check that `sprcode` is free on crates.io before the first publish.
  - [ ] `ci/deb-test.sh` in a container: installing over `codeagent`.
  - [x] The release after 1.2: remove the fallbacks to `codeagent`; the
        old directories stay hidden from children, the Debian package
        still replaces `codeagent`, and `.codeagent/` and `codeagent:`
        get a warning.
- [ ] Automatic updates: daily check in the server, `[update] auto`
      (`check` by default), `sprcode update` (RFC 0039, draft)
- [ ] The model turns on skills, and off again (also by itself at the end
      of the turn): `use_skill`, `[skills] model` (RFC 0042, accepted)
- [x] Grouped tool calls in the TUI: `Ran 5 commands`, `tui.group_tools`
      (RFC 0043)
- [x] Undo: snapshots of the conversation and of files changed by the
      file tools, `/undo [N]` (RFC 0045)
- [x] Missing tools (RFC 0046)
  - [x] `edits` for `edit_file` (step 1)
  - [x] `todo` (step 2)
  - [x] `todo`: an old list folds after a new message, and the model is
        reminded of its open items
  - [x] `move_file`, `delete_file` (step 3)
  - [x] `fetch_url` (step 4)
  - [x] Background commands (step 5)
- [x] Background commands in the status row (RFC 0056)
  - [x] The `background` request (step 1)
  - [x] The box and `/background` (step 2)
  - [x] The count in the status row, a click (step 3)
  - [x] Full output and stop (step 4)
- [x] Stable client API for other programs (RFC 0055)
  - [x] Skipping the unknown, error codes (step 1)
  - [x] Bridge version, features, the contract's tests (step 2)
  - [x] Questions with plain text (step 3)
  - [x] Stable session ids, event numbers, `attach since` (step 4)
  - [x] `client_id` on `send` (step 5)
  - [x] `watch` (step 6)
  - [x] Labels, `ls --label` (step 7)
  - [x] `server start`, `server socket` (step 8)
  - [x] Docs and security (step 9)
  - [ ] Use it from the `ri3` agent panel
- [x] Padding for tool output in the conversation (RFC 0059)
- [x] MCP client (RFC 0057)
  - [x] MCP transport and server pool (step 1)
  - [x] `sprcode mcp` and the MCP tab of the status box (step 2)
- [x] `sprcode mcp add` and `remove` (RFC 0061)
- [ ] MCP tools in a turn: names, permissions, results (RFC 0054, draft)
- [x] Images from text: `generate_image` with an image model,
      `[tools] image_model` (RFC 0047)
  - [x] Image models: `kind = "image"`, `[tools] image_model` (step 1)
  - [x] Adapters for `openai-compatible` and `gemini` (step 2)
  - [x] The tool, with reference images and a mask (step 3)
  - [x] The image back to a chat model that reads images (step 4)
  - [x] TUI entry, `o` to open, images in `/status` and `/stats` (step 5)
  - [x] `/image-gen PATH PROMPT` (step 6)
  - [ ] Try it once against the real OpenAI and Gemini image APIs (the
        tests use recorded answers).

## Security (RFC 0035)

- [x] `spec/security.md`: threat model, guards, accepted risks, checklist.
- [x] Safe terminal text in plain output; hidden characters in questions.
- [x] Imports without session rules (protocol 11).
- [x] No provider keys for commands and language servers; `keep_env`.
- [x] No redirects to providers.
- [x] Built-in rules for `.git` and for options that run commands.
- [x] Warning for a readable `api_key`.
- [x] Opt-in sandbox with `bwrap` (Linux).
- [ ] A `ci/check.sh` check that plain output goes through
      `text::safe::terminal` (RFC 0035 testing; left out, see the RFC).
- [ ] Sandbox for language servers (out of RFC 0035).

## Third security review (RFC 0048)

- [x] Imports without active skills and queued messages; a skill directory
      is readable only with a `SKILL.md`.
- [x] Words built at run time ask where a `deny` or `ask` rule may match.
- [x] Built-in asks for `find -fprint*` and `find -fls`.
- [x] Project file and `SKILL.md` read only as bounded regular files.
- [x] The user's skill directories before the workspace's.
- [x] `sh -o NAME -c STRING`: the string is checked.
- [x] More invisible characters shown in questions.
- [ ] RFC 0036 (agents) and RFC 0042 (the model turns on skills): keep
      these guards; agent files of the repository and imported files may
      not widen permissions.

## Dependency advisories (RFC 0037)

- [x] `spec/security.md`: the supply chain and how an advisory is handled.
- [x] `ci/audit.sh` with review dates; `AGENTS.md`.
- [x] Audit on every push, daily, and as a release gate (GitHub, GitLab).
- [x] Release binaries built with `cargo auditable`.
- [ ] Set the GitLab pipeline schedules, daily and weekly (project
      settings; see `docs/development.md`, "Release").
- [ ] Once, on a fork: a tag with an open advisory stops before `build`;
      the aarch64 binary from `cargo auditable zigbuild` has `.dep-v0`
      (a native release binary passing `cargo audit bin` is checked).
- [ ] Review `RUSTSEC-2025-0141` (bincode via syntect) by 2027-02-15.

## GitLab pipeline parity (RFC 0053)

- [ ] Triggers, schedules (`SPRCODE_SCHEDULE` daily and weekly), `msrv`,
      `version.sh tools`, audit on every push (step 1; built).
- [ ] arm64 jobs with `SPRCODE_ARM_RUNNER` (step 2; built).
- [ ] macOS jobs with `SPRCODE_MACOS_RUNNER` (step 3; built).
- [ ] Provenance of the GitLab release files (step 4; built).
- [x] `ci/workflows.sh`: every GitHub job has a GitLab job (step 5).
- [ ] On the GitLab server: a merge request pipeline, both schedules, and
      a pre-release tag (release links, provenance files present).
- [ ] Set `SPRCODE_ARM_RUNNER` / `SPRCODE_MACOS_RUNNER` once such runners
      exist.

## Clearer session row (RFC 0052)

- [x] Theme keys `path` and `model` in every built-in and bundled theme.
- [x] Session row: git icon (`⎇`, `git:`, `symbols = "nerd"`), colours,
      context percentage with `warning` / `error`, `session` label, no
      repeated name, shortened path, the new order of leaving out.
- [x] The server's OS user in its `hello`; shown only when its uid is not
      the TUI's; `[tui] user`.

## Git in the session row (RFC 0050)

- [x] The safe `git` runner shared with `sprcode commit` (`src/git.rs`);
      the state without scanning the work tree.
- [x] The state per session: triggers, 2 s gap, 2 s / 64 KiB limits,
      backing off after timeouts; `[tui] git`, a project file only `false`.
- [x] Session row, status box Git section, `sprcode ls` git column and
      `--json`.
- [ ] Decide whether `/settings` shows `git`: the server reads the saved
      file only when a session starts and when a turn ends, so a change in
      the box would not act at once as the other keys do.

## Pipeline hardening (RFC 0049)

- [x] Release only from `main`; `cargo publish --no-verify`.
- [x] Live tests built without the keys, run without cargo (`ci/live.sh`);
      checkouts without the token; no cache in GitLab jobs with artifacts.
- [x] `ci/workflows.sh` in `ci/check.sh`; `ci/settings.sh`.
- [x] Set the GitHub settings of `docs/development.md`, "Release" (tag ruleset,
      `main` ruleset, `crates-io` reviewer and tag rule, `live`
      environment, SHA pinning, Dependabot security updates);
      `sh ci/settings.sh` shows every line `ok`.
- [ ] Once, on a fork: a tag on a side branch stops in the `version` job.

## Subagents (RFC 0058)

- [ ] Child sessions in the server: parent link, questions, cancel,
      usage, saving and resuming (step 1).
- [ ] The `agent` tool, built-in `general` and `explore`, parallel
      groups, `explore_model` (step 2).
- [ ] Clients: live line, opening the child, Running tab, `ls` (step 3).
- [ ] Docs (step 4).

## Readme and guides

- [x] Short `readme.md` with a logo; the manual as guides in `docs/`.
- [ ] A screenshot of the TUI in `readme.md`.
- [ ] The GitHub description still says `codeagent`.

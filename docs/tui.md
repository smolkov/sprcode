# The terminal interface

```sh
sprcode                  # new session in the current directory
sprcode new ~/ws/api     # new session in another directory
sprcode -c               # continue this directory's last session
sprcode attach api       # return to a session
```

`sprcode attach` without a name opens the session list when there are several
sessions. Leaving only detaches: the session keeps running (see
[Tasks and sessions](sessions.md)).

Answers of the model start with `●`. Tool calls are one line each, with a
short name (`read`, `ls`, `search`, `edit`, `write`, `run`) and their result.

Without a terminal the TUI exits with `2`; use `sprcode run` or
`sprcode chat` there.

## Keys

### Writing

| Key | Action |
|-----|--------|
| `Enter` | Send the message. While a turn runs, it is queued. |
| `Alt-Enter`, `Shift-Enter` | New line. `Shift-Enter` needs a terminal that reports it. |
| `Up` / `Down` | Earlier messages of the session. |
| `Ctrl-V` / `Alt-V` | Paste a screenshot from the clipboard as `[Image #1]`, or its text. |
| `Esc`, `Ctrl-C` | Cancel the running turn. Without one, `Ctrl-C` clears the input. |
| `Ctrl-C` twice, `Ctrl-D` on empty input | Detach. |

`/image PATH` and image files dropped on the terminal work too. Models read
images when their table has `images = true` (default for `anthropic` and
`gemini`).

### Model, agent and sessions

| Key | Action |
|-----|--------|
| `Ctrl-O` | Choose the model: type to filter, `Up` / `Down` select, `Enter` changes it, `Esc` closes. |
| `Shift-Tab` | In the input: the next agent (`build`, `plan`, then yours). |
| `Ctrl-N` / `Ctrl-P` | Attach to the next / previous session. |
| `Ctrl-S` | Open the session list. |

In the session list:

| Key | Action |
|-----|--------|
| `Enter` | Attach. |
| `n` | New session: workspace, name, then the model. |
| `r` | Rename. |
| `Space` | Mark. |
| `d` | Delete the marked sessions, or the selected one. |
| `/` | Filter. |
| `Esc` | Close. |

Switching keeps each session's unsent input, scroll position and expanded
tool calls. When the attached session ends, the session list opens.

### Reading the conversation

| Key | Action |
|-----|--------|
| `PgUp` / `PgDn`, mouse wheel | Scroll. |
| `Ctrl-Home` / `Ctrl-End` | Go to the start / the end, and follow again. |
| `Ctrl-Y` | Copy the last answer. |
| `Ctrl-T` | Show or hide the tool calls of the last turn. |
| `Tab` | Switch to the conversation. |

After `Tab`, in the conversation:

| Key | Action |
|-----|--------|
| `Up` / `Down` | Select an entry. |
| `Enter` | Expand a tool call. |
| `o` | Open the tool call in a view with all of it (`/` search, `y` copy, `w` wrap). |
| `y` / `Y` | Copy the entry / its code block. |
| `?` | Show help. |

With the mouse:

- Drag to select and copy; wrapped lines are joined and markers left out.
- Double click selects a word, triple click a line.
- Click a tool call for a short look, double click it for the whole result.
- `Shift`-drag uses the terminal's own selection.

## Answering questions

A tool call that needs permission opens a prompt:

| Key | Answer |
|-----|--------|
| `y` | Yes, this time. |
| `a` | Always. `Tab` widens the rule, `←` / `→` choose this session, this workspace or everywhere ([saved answers](security.md#saved-answers)), `Enter` confirms. |
| `n` | No. |
| `e` | No, with a message to the model. |
| `Esc` | No, and cancel the turn. |

A turn at its [limit](configuration.md#limits) asks `y` continue or `n` stop.
Which calls ask is set by the [permissions](security.md#permissions).

## Slash commands

Type `/` in the empty input to list them: type to search, `Up` / `Down`
select, `Enter` runs, `Tab` completes, `Esc` closes the list and keeps the
text. After `/attach `, `/model `, `/skills ` and `/agent ` a list offers the
names the same way. Dimmed commands come with a later version. A message that
starts with `/` is written `//…`.

**Sessions**

| Command | Action |
|---------|--------|
| `/sessions` | The session list. |
| `/new [NAME]` | New session in the same workspace. The model picker starts on `default_model`, so `Enter` takes it. |
| `/attach [NAME]` | Attach to a session. |
| `/rename NAME` | Rename the session. |
| `/detach`, `/quit` | Leave; the session keeps running. |
| `/kill` | Delete the session, after a confirmation. |

**Model and behaviour**

| Command | Action |
|---------|--------|
| `/model [PROVIDER/MODEL]` | Change the model; without one, choose it as with `Ctrl-O`. `--default` also makes it the default of new sessions. |
| `/agent [NAME]` | Choose or set the session's [agent](extending.md#agents). |
| `/agents running` | Every running session with its agent and what it does now. `Enter` attaches, `a` changes its agent. |
| `/skills [NAME]` | Choose the session's [skills](extending.md#skills); with a name, turn one on or off. |
| `/instructions` | The [project instructions](extending.md#project-instructions) the model got. |

**Work**

| Command | Action |
|---------|--------|
| `/diff` | The changes of the last turn, by edits and commands. |
| `/undo [N]` | Go back one turn, or N (see [Undo](sessions.md#undo)). |
| `/compact [HINT]` | Shorten the conversation: a summary in place of the earlier messages (see [Long conversations](sessions.md#long-conversations)). |
| `/copy [N\|code]` | Copy the last answer, the one N back, or its last code block. |
| `/background` | The background commands and what they print. |
| `/image-gen PATH PROMPT` | Make an image with the [image model](extending.md#images). |

**Status and settings**

| Command | Action |
|---------|--------|
| `/help` | Help. |
| `/status [NAME]` | This session, or another one (see [Status and statistics](#status-and-statistics)). |
| `/stats [7d\|30d\|all]` | Statistics over all sessions. |
| `/permissions` | The rules in effect and where they come from; `Delete` removes a [saved answer](security.md#saved-answers). |
| `/lsp`, `/mcp` | The [language servers](extending.md#language-servers) / [MCP servers](extending.md#mcp-servers): `r` restart, `k` stop. |
| `/settings` | Change the `[tui]` settings. |
| `/theme [NAME]` | Choose a theme. |

## What the screen shows

### Session row

From left to right:

1. **Workspace**, in the theme's `path` colour. On a narrow terminal it is
   shortened to `~/w/r/sprcode` before it is left out. When the server runs as
   another OS user than you, it reads `root:~/ws/project`
   (`[tui] user = false` hides the user).
2. **Session name**, only when it is not the workspace's last directory.
3. **Git state**: the branch, how far it is ahead of and behind its upstream
   as last fetched, and a merge or rebase in progress.
4. **Agent**, then the **model** in the theme's `model` colour.
5. **Place among all sessions**: `session 1/3`.
6. **Context used**: `12.3k/200k 6%`, in the warning colour from 80 % and the
   error colour from 95 %.
7. **Tokens used by the session**: `in 45.1k out 3.2k`. Input counts the
   history again with each request, so this is neither the context size nor a
   bill.

The git state looks like this:

| Shown | Meaning |
|-------|---------|
| `⎇ main ↑2 ↓1` | Two commits ahead, one behind. |
| `⎇ main (rebase)` | A rebase is in progress. |
| `⎇ @a1b2c3d` | Detached head. |
| `git:main` | With ASCII symbols. `symbols = "nerd"` shows a Nerd Font's branch glyph. |

The server reads it with a few `git` calls that do not scan the work tree and
run nothing from the repository's configuration. `[tui] git = false` turns it
off, also in a project file. `/status` has a Git section, and `sprcode ls` a
git column (`git` in `--json`).

### Activity line

While the session works, a line above the input shows what it does, since
when, and the output tokens of the turn:

```
✻ Prestidigitating… (14s · ↓ 1.2k tokens · Esc cancel)
```

The glyph turns to the warning colour when the model has been quiet for 30 s.
`activity = "plain"` in `[tui]` says `Thinking…` instead of a playful verb,
`"off"` hides the line.

## Status and statistics

`/status` shows the attached session, `/status NAME` another one, running or
saved. It updates while open; `Esc` closes it. It has:

- state, workspace, clients, and where the session is saved
- the model with its key, context use and settings
- the running turn against `[limits]`
- statistics over the whole session: turns, requests, retries, errors,
  tokens, time spent working, tool calls per tool, and questions by answer
  and client

`/stats` opens the same box on its Global tab (`Tab` switches): all sessions
of the server for the last 7 days, 30 days or all time (`7`, `3`, `a`). It
counts sessions, turns, requests, tokens and working time, with a table per
model and its share of the tokens, and a chart of tokens per day. `R` counts
again.

## Themes

`/theme` lists the themes and previews the selected one; `Enter` takes it and
saves it as the default. `/theme NAME` does so directly.

| Kind | Themes |
|------|--------|
| Built in | `terminal`, `dark`, `light` |
| Dark | `atom-one-dark`, `flexoki-dark`, `gruvbox-dark`, `material-oceanic`, `monokai`, `nightfox`, `nord`, `solarized-dark`, `textual-dark`, `tokyo-night` |
| Light | `emacs`, `flexoki-light`, `one-light`, `solarized-light` |

Your own themes go in the config file as `[themes.NAME]`, or as files in
`~/.config/sprcode/themes/`, e.g. `themes/mine.toml`:

```toml
base       = "dark"       # terminal | dark | light
background = "#282c34"    # optional: paints the whole screen
text       = "#abb2bf"
accent     = "#61afef"
path       = "#56b6c2"    # the workspace in the session row
model      = "#c678dd"    # the model in the session row
```

## Settings

`/settings` shows the `[tui]` settings: change one with `Enter` or `Left` /
`Right` and see it at once, `d` sets the default, `s` saves into the config
file (comments and order stay), `Esc` closes.

| Key in `[tui]` | What it does |
|----------------|--------------|
| `symbols` | `auto`, `unicode`, `ascii`, or `nerd` for a Nerd Font. |
| `mouse` | Off: the terminal's own text selection works. |
| `tool_output_lines` | Lines of tool output shown before it is cut (20). |
| `tool_preview` | Under finished calls: `changes` (diffs, the end of command output and the files a command changed), `all` or `none`. |
| `group_tools` | On: finished calls of one tool in a row show as one line, `▸ Ran 5 commands`, which a click or `Enter` opens. |
| `group_tools_min` | Calls needed for a group (2). |
| `clipboard` | `auto` (OSC 52, plus `wl-copy` / `xclip` / `xsel` / `pbcopy` when local), `osc52`, `command` or `off`. |
| `syntax_highlight` | Colours code blocks, diffs, new files and commands by their language. |
| `activity` | The [activity line](#activity-line). |
| `git`, `user` | Parts of the [session row](#session-row). |
| `timestamps` | Show the time of each entry. |
| `scroll_lines` | Lines per mouse-wheel step (3). |
| `max_fps` | Redraw limit (30). |

`expand_tool_calls = true` still works and means `tool_preview = "all"`.

### Syntax colours

The `code` key of a theme names its syntax theme: `ansi` (the terminal's 16
colours), a bundled theme's name, `base16-ocean.dark`, `InspiredGitHub`,
`Solarized (dark)`, …. Each bundled theme uses the syntax colours of its own
scheme. The grammars are those `bat` ships (TOML, TypeScript, TSX,
Dockerfile, Terraform, …).

`sprcode chat` and the questions of `sprcode run` highlight the same way,
always with `ansi`. `NO_COLOR` turns colours off.

Details: [`spec/tui.md`](../spec/tui.md).

# Configuration: TUI

`[tui]` and `[themes]`: settings of the terminal interface, themes and
theme files. Part of the [configuration](config.md) specification.

Settings for the full-screen interface (see [`tui.md`](tui.md)). Only allowed
in the user file, except `git = false` (see [Project files](config-permissions.md#project-files)).
All keys are optional; the values shown are the defaults.

```toml
[tui]
theme             = "terminal"  # terminal | dark | light | a bundled theme | a [themes.NAME] table or themes/NAME.toml
symbols           = "auto"      # auto | unicode | ascii | nerd
mouse             = true        # capture the mouse: wheel, drag to copy, click; false keeps the terminal's selection
tool_output_lines = 20          # lines of tool output shown before "… N more lines"; 0 = no limit
tool_preview      = "changes"   # changes | all | none: what finished tool calls show
group_tools       = true        # finished calls of one tool in a row as one line: "Ran 5 commands"
group_tools_min   = 2           # fewest calls that form a group, 2–100
clipboard         = "auto"      # auto | osc52 | command | off: how copied text reaches the clipboard
syntax_highlight  = true        # colour code blocks, diffs, new files and commands by their language
timestamps        = false       # show the time of each user message and answer
scroll_lines      = 3           # lines per mouse-wheel step
max_fps           = 30          # redraw limit, 1–120
activity          = "playful"   # playful | plain | off: the line while the session works
git               = true        # the git state of the workspace in the session row
user              = true        # the server's OS user before the path, when it is not yours
```

| Key | Meaning |
|-----|---------|
| `theme` | Colour theme, see [Themes](#themes). |
| `symbols` | `auto` uses Unicode symbols (`✓ ✗ ▸ ▾`) when the locale is UTF-8, otherwise ASCII (`+ x > v`). `nerd` is `unicode` with the Powerline branch glyph `` (U+E0A0) of a Nerd Font before the branch in the session row instead of `⎇` (RFC 0052); `auto` never picks it. |
| `mouse` | When `true`, the mouse wheel scrolls the conversation, a drag selects and copies text, and a click on a tool call expands it ([`tui-conversation.md`](tui-conversation.md), "Copy"); the terminal's own selection then needs `Shift` held (in most terminals). |
| `tool_output_lines` | Maximum lines of a tool's output shown in an expanded entry or a preview before it is cut. The full text is shown with `Enter` on the call, and in the details view (`o`). |
| `tool_preview` | What finished tool calls show below their summary ([`tui-conversation.md`](tui-conversation.md), "Conversation entries"): `changes` the diff of edits and writes, the last lines of commands with the files they changed, and the error of failed calls; `all` every call expanded; `none` one line each. Calls waiting for permission are always expanded. |
| `group_tools` | Show finished calls of one tool that follow each other as one line, `▸ Ran 5 commands`, which a click or `Enter` opens ([`tui-conversation.md`](tui-conversation.md), "Conversation entries", RFC 0043). `false` shows each call on its own. |
| `group_tools_min` | The fewest calls that form a group, 2–100. |
| `expand_tool_calls` | Deprecated: `true` reads as `tool_preview = "all"`; `tool_preview` wins when both are set. |
| `clipboard` | How copied text reaches the clipboard ([`tui-conversation.md`](tui-conversation.md), "Copy"): `auto` the terminal's OSC 52 sequence and, when the session is local, `wl-copy`, `xclip`, `xsel` or `pbcopy`; `osc52` only the sequence; `command` only the command; `off` nothing. Also whether `Ctrl-V` may read images from it ([`tui-conversation.md`](tui-conversation.md), "Images"): `auto` when local, `command` always, `osc52` and `off` never. |
| `syntax_highlight` | Colour code by its language ([`tui-settings.md`](tui-settings.md), "Syntax highlighting"), in the TUI and in `sprcode chat` and the questions of `sprcode run` (RFC 0060); `false` for slow terminals or plain output. |
| `timestamps` | Prefix entries with `HH:MM`. |
| `scroll_lines` | Mouse-wheel scroll step. |
| `max_fps` | Upper limit for redraws per second. |
| `git` | The git state of the workspace in the session row, the status box and `sprcode ls` (RFC 0050; [`tui-status.md`](tui-status.md), "Token counters"). `false` hides it, and the server then runs no `git` for the session at all. Read from the workspace's configuration when the session starts and when a turn ends. A project file may set `false`, not `true`. |
| `user` | The OS user the server runs as, before the workspace in the session row (`root:~/ws/project`), when it is not the user of the TUI (RFC 0052; [`tui.md`](tui.md), "Layout"). `false` shows the path alone. |
| `activity` | The activity line above the input while the session works ([`tui-conversation.md`](tui-conversation.md), "Activity line"). `playful`: a playful verb per turn with a shimmer; `plain`: `Thinking…` and `Writing…`; `off`: no line (tool call spinners still move). |

## Themes

A theme gives a colour to each part of the interface.

| Theme | Meaning |
|-------|---------|
| `terminal` | Uses only the terminal's 16-colour palette, so it follows the terminal's own theme. Default. |
| `dark` | Built-in theme for dark backgrounds, using 256 colours. |
| `light` | Built-in theme for light backgrounds, using 256 colours. |
| `atom-one-dark`, `nord`, `gruvbox-dark`, `solarized-light`, `emacs`, `flexoki-dark`, `flexoki-light`, `material-oceanic`, `monokai`, `nightfox`, `one-light`, `solarized-dark`, `textual-dark`, `tokyo-night` | Bundled with `sprcode`, see [Theme files](#theme-files). |
| `NAME` | A theme defined as `[themes.NAME]` in the user file, or as a theme file `themes/NAME.toml`. |

`dark` and `light` use the 256 colours:

| Key | `dark` | `light` |
|-----|--------|---------|
| `background` | 234 | 231 |
| `text` | 252 | 235 |
| `dim` | 244 | 245 |
| `user` | 117 bold | 25 bold |
| `accent` | 75 | 26 |
| `border` | 240 | 250 |
| `selection` | background 238 | background 254 |
| `success`, `diff_add` | 114 | 28 |
| `error`, `diff_remove` | 203 bold | 160 bold |
| `warning` | 221 | 136 |
| `path` | 109 | 30 |
| `model` | 176 | 90 |

`terminal` uses the 16 colours (`path` cyan, `model` magenta), and the dim
and reversed attributes for `dim`, `border` and `selection`; a custom theme that sets one of these uses the
colour instead.

A custom theme starts from a built-in one and changes some colours:

```toml
[themes.solar]
base = "dark"               # theme to start from: terminal | dark | light
user        = "cyan"
accent      = "#e5a50a"
diff_add    = "#26a269"
diff_remove = "#c01c28"
code        = "Solarized (dark)"   # syntax highlighting theme
```

| Colour key | Used for |
|------------|----------|
| `background` | Painted over the whole screen when set; text without a colour then gets the `text` colour. Without it the terminal's background stays, as for `terminal`. `dark` and `light` paint theirs, so each reads on a terminal of the other kind; a custom theme over them inherits it, and `background = "default"` keeps the terminal's. |
| `text` | Normal text: model answers. |
| `dim` | Notices, hints, collapsed tool results. |
| `user` | User messages. |
| `accent` | Header, selected entries, active border. |
| `border` | Inactive borders and separators. |
| `selection` | Background of the selected row in lists. |
| `success` | `✓` and successful tool results. |
| `error` | `✗`, errors. |
| `warning` | `?` waiting for permission, `●` waiting sessions, `⚠` marks. |
| `diff_add` | Added lines in diffs. |
| `diff_remove` | Removed lines in diffs. |
| `path` | The workspace and the user name in the session row (RFC 0052). Bold with `NO_COLOR`. |
| `model` | The model in the session row; the provider before it stays `dim` (RFC 0052). Bold with `NO_COLOR`. |
| `code` | The syntax theme for code: `ansi` (on the terminal's 16 colours), `atom-one-dark`, `nord`, `gruvbox-dark`, `emacs`, `flexoki-dark`, `flexoki-light`, `material-oceanic`, `monokai`, `nightfox`, `one-light`, `textual-dark`, `tokyo-night` (the syntax colours of the bundled themes of that name), `base16-ocean.dark`, `base16-eighties.dark`, `base16-mocha.dark`, `base16-ocean.light`, `InspiredGitHub`, `Solarized (dark)` or `Solarized (light)`. Without it: `ansi` over `terminal`, `base16-ocean.dark` over `dark`, `InspiredGitHub` over `light`. Another name is an error. |

Colour values: one of the 16 ANSI colour names (`black`, `red`, `green`,
`yellow`, `blue`, `magenta`, `cyan`, `white`, and `bright_` + each of them),
a 256-colour index (`0`–`255`), `"#rrggbb"`, or `"default"` (the terminal's
default foreground or background). In a terminal without true-colour support
(`COLORTERM` is not `truecolor` or `24bit`), `#rrggbb` is shown as the
nearest of the 6×6×6 cube and the grey ramp of the 256 colours.

A theme may not set `base` to itself or to another custom theme; without
`base` it starts from `terminal`. A custom theme may not use the name of a
built-in theme. An unknown colour key or value is a load error.

The environment variable `NO_COLOR` (any value) turns all colours off,
whatever the theme. `SPRCODE_THEME` overrides `tui.theme` for one run.

## Theme files

A theme can also be a file of its own, so it can be shared and copied without
editing the configuration.

- **Directory:** `themes/` next to the user file, so
  `$XDG_CONFIG_HOME/sprcode/themes/` by default, or next to the `--config` file.
  Each `NAME.toml` there is the theme `NAME`; a name has letters, digits, `-`
  and `_`. Other files are ignored, and so is a missing directory.
- **Content:** the keys of a `[themes.NAME]` table, at the top level:

  ```toml
  # ~/.config/sprcode/themes/nord.toml
  base        = "dark"
  background  = "#2e3440"
  text        = "#d8dee9"
  accent      = "#81a1c1"
  ```

- **Bundled:** `atom-one-dark`, `nord`, `gruvbox-dark` and `solarized-light`,
  then `emacs`, `flexoki-dark`, `flexoki-light`, `material-oceanic`, `monokai`,
  `nightfox`, `one-light`, `solarized-dark`, `textual-dark` and `tokyo-night`
  come with `sprcode`, in this order and in this format (`themes/` in the
  source), so one can be copied into the directory and changed. Each sets every
  colour key, `background` included, and its `code`; the header comment names
  the source and licence of its colours. `emacs` is GNU Emacs without a custom
  theme, its default light faces.
- **Precedence:** a `[themes.NAME]` table, then a file, then a bundled theme. A
  file `nord.toml` replaces the bundled `nord`, and so does a table. A table and
  a file of the same name are an error. `terminal`, `dark` and `light` cannot be
  replaced.
- `base` is one of `terminal`, `dark`, `light`, as for tables.
- **Errors** name the theme file and line. A broken theme file is a load error
  only if it is the theme in use (`tui.theme` or `SPRCODE_THEME`); otherwise it is
  left out, and the TUI's theme list shows it with its error. A broken file
  does not fall back to a bundled theme of its name.
- `sprcode` never writes into the directory.

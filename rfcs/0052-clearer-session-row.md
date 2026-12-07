# Clearer session row

- RFC: 0052
- Status: done
- Milestone: none
- Spec: [`spec/tui.md`](../spec/tui.md), "Layout", "Git in the session
  row"; [`spec/tui-status.md`](../spec/tui-status.md), "Token counters";
  [`spec/config.md`](../spec/config.md), "TUI", "Themes"

## Summary

The session row becomes easier to read. The branch gets a git icon, so it
is not taken for a session or agent name. The workspace shows the OS user
the server runs as when it is not the user of the TUI
(`root:~/ws/project`). The workspace and the model get colours
of their own, set by the theme, instead of `dim`. A few smaller changes
make the rest of the row say what it means: the context usage as a
percentage that turns `warning` and `error` when it fills up, the position
`1/3` with a label, the session name left out when it only repeats the
workspace's directory, and a long path shortened before it is dropped.

## Motivation

Today the row is one dim line of words split by `·`:

```
project · ~/ws/project · main ↑2 · build · anthropic/sonnet · 1/3 ●1 · 12.3k/200k · in 45.1k out 3.2k
```

- `main` looks like any other name; only its `accent` colour sets it
  apart, and with `NO_COLOR` or the `terminal` theme not even that.
- The path does not say whose home `~` is; sessions of a server that runs
  as another user (`sudo`, a container, a shared machine) look the same.
- The path and the model, the two parts the user looks for most, are as
  dim as the counters around them.
- `1/3` and `12.3k/200k` need knowing what they are; a full context is
  only seen by doing the sum.

## Scope

In: the session row of the TUI, two new theme colour keys, their values
in the built-in and bundled themes, ASCII forms.

Out: the status row (state and key hints); the status box; `sprcode ls`
and `sprcode chat` (they keep their columns; the user name could follow
later); Nerd Font icons beyond the one setting below; cost in money.

## Design

### Git icon

The branch is written after an icon: `⎇ main ↑2`. `⎇`
(U+2387) is in most monospace fonts and needs no patched font. In ASCII
(`tui.symbols`) it is `git:main ^2`. A detached head stays `⎇ @a1b2c3d`.
`symbols = "nerd"` uses the Powerline branch glyph ``
(U+E0A0) for users with a Nerd Font; `auto` never picks it. The icon is
dim, the branch stays `accent`; it is dropped together with the branch.

### User name

When the server runs as another OS user than the TUI, the workspace is
written as `USER:PATH`, as a shell prompt does: `root:~/ws/project`. When
both are the same user, the usual case, the row shows the path alone, so
the name marks the unusual case and costs no room otherwise.

- The name is the OS user the server runs as, since that is whose rights
  tools and commands have and whose home `~` is. The server reads it once
  at start (`USER`, then `LOGNAME`, then the user database) and sends it
  with its uid in its `hello` as optional `user`, so the protocol version
  stays.
- The TUI compares the uid with its own. When the server does not name
  its user, nothing is shown.
- It is cleaned of escape sequences and control characters and cut at 16
  cells with `…`, as the branch is.
- `[tui] user = true` (default) turns it on; `false` shows the path alone.
- On a narrow terminal the user name goes before the path does.

### Colours of their own

Two new theme colour keys:

| Key | Used for | `terminal` | `dark` | `light` |
|-----|----------|------------|--------|---------|
| `path` | The workspace and the user name in the session row | cyan | 109 | 30 |
| `model` | Provider and model in the session row | magenta | 176 | 90 |

- The provider stays dim and only the model takes the colour:
  `anthropic/` dim, `sonnet` in `model`; the model is the part that
  changes.
- The bundled themes get values from their own palettes (their cyan and
  magenta, or nearest); a custom theme without the keys takes them from
  its `base`.
- With `NO_COLOR` the path is bold and the model is bold, so they still
  stand out.

### Smaller changes

- **Context as a percentage.** `12.3k/200k 6%`; the part turns `warning`
  at 80 % and `error` at 95 %. Without a known limit only
  the tokens, as now.
- **Position with a label.** `1/3` becomes `session 1/3`; `●1` stays after
  it. The label goes first on a narrow terminal.
- **No repeated name.** When the session's name is the last directory of
  the workspace (`project` and `~/ws/project`), the name is left out; the
  path says it.
- **Shorter path before none.** On a narrow terminal the path is first
  shortened the way `fish` does (`~/w/r/sprcode`: every directory but the
  last to its first letter), and dropped only when that is still too long.

### Row and order of leaving out

```
~/ws/project · ⎇ main ↑2 · build · anthropic/sonnet · session 1/3 ●1 · 12.3k/200k 6% · in 45.1k out 3.2k
```

With the server running as another user it starts `root:~/ws/project`.

On a narrow terminal, in this order: the tokens, the `session` label, the
user name, the shortened path, the path, ahead and behind, the agent, the
branch with its icon; then the rest is cut with `…`.

### Code

| Place | Change |
|-------|--------|
| `src/tui/view/info.rs` | The new parts, tones `Path`, `Model`, `Level`; the longer list of drops. |
| `src/tui/style.rs` | `Styles.path`, `Styles.model`; `Symbols.branch`; `symbols = "nerd"`. |
| `src/config/` | The theme keys, their values in every built-in and bundled theme; `[tui] user`. |
| `src/protocol/`, `src/server/`, `src/startup.rs` | `ServerHello.user`, read once at server start. |

## Spec changes

- `spec/tui.md`, "Layout": the new row; "Git in the session row": the
  icon.
- `spec/tui-status.md`, "Token counters": the percentage, its colours, the
  order of leaving out.
- `spec/config.md`, "TUI": `user`, `symbols = "nerd"`; "Themes": `path`,
  `model` and their values.
- `spec/architecture.md`, "Protocol": `user` in the server's `hello`.

## Implementation plan

1. **Theme keys**
   - Status: done
   - Files: `src/config/`, `src/tui/style.rs`, `spec/config.md`
   - Result: `path` and `model` load from every theme, with defaults.
   - Tests: each built-in and bundled theme has both; a custom theme
     inherits them from `base`; an unknown value is a load error.

2. **Session row**
   - Status: done
   - Files: `src/tui/view/info.rs`, `src/tui/style.rs`, `spec/tui.md`,
     `spec/tui-status.md`
   - Result: icon, colours, percentage, label, no repeated name, shortened
     path, the new order of leaving out.
   - Tests: snapshots at 60, 90 and 140 columns; ASCII; `NO_COLOR`; 79 %,
     80 % and 95 % context; name equal to and different from the directory.

3. **User name**
   - Status: done
   - Files: `src/protocol/`, `src/session/`, `src/config/`,
     `src/tui/view/info.rs`, `spec/architecture.md`, `spec/config.md`
   - Result: `root:~/ws/project` when the server's user differs from the
     TUI's; the path alone when they are the same; `[tui] user = false`
     hides it.
   - Tests: the same user, another user, either name unknown, a name with
     an escape sequence; an old server without `user` shows the path
     alone.

4. **Docs**
   - Status: done
   - Files: `readme.md`, `CHANGELOG.md`, `todo.md`, `rfcs/readme.md`
   - Tests: `cargo fmt`, `clippy -D warnings`, `cargo test`, `ci/check.sh`.

## Alternatives

- **The word `git` before the branch in Unicode too.** Clear without a
  font, but four cells more on every row; kept for ASCII only.
- **Labels for every part** (`model: sonnet`). Clearest, but the row would
  no longer fit 80 columns; colours do the same job in less space.
- **The user name in the TUI** (the client's `USER`). Wrong when the
  server runs as another user, which is the case the name is for.
- **The user name always.** Says the same thing on almost every row and
  takes room from the path.
- **`user@host`.** The host only helps with a remote server, which
  `sprcode` does not have yet.

## Open questions

None; see "Decisions".

## Decisions

- The icon is `⎇` by default; the Nerd Font glyph only with
  `symbols = "nerd"` (2026-12-07).
- `path` and `model` are cyan and magenta tones, as in the table of
  "Colours of their own" (2026-12-07).
- All four smaller changes are kept: the percentage, the `session` label,
  no repeated name, the shortened path (2026-12-07).
- The user name is shown only when the server runs as another user than
  the TUI (2026-12-07).
- The context turns `warning` at 80 % and `error` at 95 % (2026-12-07).
- Built (2026-12-07):
  - The server's user goes in its `hello`, not in `SessionInfo`: it is
    the same for every session, and the `hello` is read once per
    connection. It carries the uid too, and the TUI compares uids rather
    than names, so two names for one uid (`USER` changed by hand) do not
    show a user.
  - The name falls back to the user database when `USER` and `LOGNAME`
    are unset.
  - On the smallest screen (40 columns) the git test's row still fits
    after the branch is left out; the cut with `…` is tested on a longer
    row.

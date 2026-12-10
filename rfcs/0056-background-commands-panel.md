# Background commands in the status row

- RFC: 0056
- Status: accepted
- Milestone: none
- Spec: [`spec/tui.md`](../spec/tui.md), "Layout", "Keys";
  [`spec/tui-boxes.md`](../spec/tui-boxes.md);
  [`spec/tui-input.md`](../spec/tui-input.md), "Input editor";
  [`spec/architecture.md`](../spec/architecture.md), "Protocol";
  [`spec/tools-run.md`](../spec/tools-run.md), "Background commands"

## Summary

The status row says how many background commands (RFC 0046) of the session
run. A click on it, or `/background`, opens a box with all of them and
everything known about the selected one, its output included.

## Motivation

A development server or a watcher goes on after the turn, and nothing on
the screen says so. The status box lists the commands in one row each, but
only the model can read what they print.

## Scope

In: background commands of the attached session.

Out: sessions working in the background (the session list shows them);
starting a command from the box, or typing into one; commands of other
sessions; `sprcode chat`.

## Design

### Status row

```
  idle · ▶ 2 background · /help · Ctrl-D detach
```

The part comes after the state, in the `accent` colour, and only while a
command runs. In ASCII it is `> 2 background`. The count is part of the
session info (`background_running`), so it comes with the `list` the TUI
asks for every 2 s anyway, as the git state does.

A click on the part opens the box. It does nothing while a question or
another box is open. Without the mouse (`tui.mouse = false`) there is
`/background`.

### Box

```
── Background commands ─ 2 running ───────────────────────────────────────────
▶ bg2  npm run dev    running 2m 05s  300 B
  bg3  cargo watch    running 40s     12 kB
  bg1  cargo build    exit code 0     2 kB

Command    npm run dev
Directory  ~/ws/project
Started    14:02 ─ running 2m 05s ─ pid 4711
Output     300 B ─ the model has read 120 B
  > vite dev
  Local: http://localhost:5173/

Up Down select ─ Enter full output ─ s stop ─ Esc close
──────────────────────────────────────────────────────────────────────────────
```

- A box at the bottom like the others (RFC 0024). Running commands come
  first, in the order they started, then the ended ones, newest first.
- It asks again every second while a command runs, else after an event of
  the session. The selection stays on its command by id.
- `Enter` opens all the kept output in the details view, from its end: a
  picture of that moment, to search and copy.
- `s` stops the selected command after a yes, as the status box does.

### Reading the output

A new request `background` names a session, maybe a command, and whether
all its output is wanted. It answers with the commands and the details of
the one named: directory, pid, bytes the model has read, and the output.

- It reads beside `command_output`, not through it: that one moves the
  mark up to which the model has read, and the model would miss what the
  user looked at.
- Without `full` the output is the last 100 lines of the last 64 KiB.
  With it, all that is kept (1 MiB).
- Output is cleaned of escape sequences and its secrets are hidden, as in
  tool results. Both run on the blocking pool: they may take a while for
  1 MiB.
- The end time of a command, its directory and pid are new in `JobInfo`
  and `Job`.
- An older server would end the connection at the unknown request, so the
  protocol version goes from 17 to 18.

## Spec changes

- `spec/architecture.md`, "Protocol": version 18, `background`,
  `background_running`.
- `spec/tools-run.md`, "Background commands": where the user sees them.
- `spec/tui.md`: the status row, the click, the list of boxes.
- `spec/tui-boxes.md`: new section "Background commands".
- `spec/tui-input.md`: `/background`.

## Implementation plan

1. **Server**
   - Status: todo
   - Files: `src/tools/jobs.rs`, `src/tools/clean.rs`, `src/protocol/`,
     `src/session/`, `src/server/requests.rs`
   - Result: `background` answers; the session info counts running commands.
   - Tests: the request does not move the model's mark; end time, tail and
     full output; escape sequences and secrets; unknown ids, saved sessions.
2. **Box and `/background`**
   - Status: todo
   - Files: `src/tui/background.rs`, `src/tui/view/background.rs`,
     `src/tui/app/background.rs`, `src/tui/commands.rs`
   - Result: the box lists the commands and shows the selected one.
   - Tests: frames, selection by id, when it asks again, what closes it.
3. **Status row and click**
   - Status: todo
   - Files: `src/tui/view/status.rs`, `src/tui/view/mod.rs`, `src/tui/app.rs`
   - Result: the count in the status row; a click opens the box.
   - Tests: shown and hidden, ASCII, a click on and beside it, a click with
     a box or a question open.
4. **Full output and stop**
   - Status: todo
   - Files: `src/tui/app/background.rs`, `src/tui/view/background.rs`
   - Result: `Enter` and `s`.
   - Tests: the details view opens at its end and copies; stop asks first.

## Alternatives

- **The status box instead of a new one.** It shows the whole session in
  one long list; there is no room for output or a selection.
- **Pushing the output as events.** Events go into the session log, and a
  busy watcher would fill it. Asking while the box is open costs nothing
  when it is closed.

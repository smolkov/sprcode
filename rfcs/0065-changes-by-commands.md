# Changes by commands in the conversation

- RFC: 0065
- Status: draft
- Milestone: `todo.md`, "Next milestones", "Changes by commands"
- Spec: [`tools-run.md`](../spec/tools-run.md), "run_command";
  [`tui-conversation.md`](../spec/tui-conversation.md), "Conversation
  entries", "Details view"; [`protocol.md`](../spec/protocol.md), "Messages";
  [`security.md`](../spec/security.md)

## Summary

When a `run_command` call changes files of the workspace (`sed -i`,
`cargo fmt`, a script), the conversation shows what changed: a short diff
below the command, as for an edit. A long diff is cut; a click on its
`… N more lines` row opens all of it.

## Motivation

`edit_file` and `write_file` show their diffs. A command that changes the
same files shows only its output, often nothing at all. The user has to run
`git diff`, which mixes the change with all the others, and may not notice
the change in the first place.

## Scope

In:

- Foreground `run_command` calls: files created, changed, deleted and
  renamed in the workspace, also when the command failed, timed out or was
  cancelled.
- The preview, the details view, `/diff`, and a line in `sprcode chat`.

Out:

- Background commands and MCP tools: their changes have no clear end.
- Files outside the workspace, ignored files (`target/`) and `.git`.
- Undoing these changes. RFC 0045 stays as it is: `/undo` names the command
  and does not put its files back.
- Telling the model. It gets the same result as today, so no more tokens.
- `sprcode run` and its report.

## Design

Everything in this section is a **(proposal)**.

### Finding the changes

The server compares the workspace before and after the command. It does not
guess from the command line: `make` or `./fix.sh` can change anything.

1. **Before**, after the permission question is answered: walk the workspace
   as `list_files` does (ignored files and `.git` left out, links not
   followed) and note size, mode, inode, modification and change time of
   each regular file. Keep the content of each, as the old side of the diff.
2. Run the command.
3. **After**, when its process group has ended: walk again. Only files whose
   notes differ are read and compared. Same content and mode: no change (a
   `touch`).

- **The old contents are cached** in the server's memory, one cache per
  workspace, shared by its sessions. The first command of a session reads
  the files; later ones read only what changed in between. The cache goes
  when no session of the workspace had a turn for 10 minutes.
- A file changed less than 50 ms before it was read is read again at the
  next command, as a second change could carry the same time.
- Both walks run off the async threads, so other sessions are not held up.
- A deleted and a new file with the same content are one rename.

| Limit | Value | Beyond it |
|-------|-------|-----------|
| Files walked | 50,000 | Nothing is shown for this workspace; one notice per session |
| Time of each walk | 2 s | As above, for this command; after three in a row, for the session |
| One file | 512 KiB | Named without a diff |
| Cache per workspace | 64 MiB | Files that do not fit are named without a diff |
| Diffs of one call | 256 KiB | The other files are named without a diff |
| Files named in one call | 200 | `… and 340 more files` |

The diff says what changed **while** the command ran. An edit the user or
another session made in that time is in it too; the server cannot tell them
apart.

### What is sent and saved

The last `tool_call` event of the call gets an optional `changes`:

| Field | Meaning |
|-------|---------|
| `files` | Per file: `path`, `kind` (`created`, `changed`, `deleted`, `renamed` with `from`), `added` and `removed` lines, `diff`, or `note` in place of a diff. |
| `more` | Files left out of the list. |

`note` is `binary`, `too large`, `protected file`, `old content not kept` or
`mode 644 → 755`. The field is missing when nothing changed. It is saved
with the event, so a resumed session shows the same. Clients that do not
know it ignore it; the feature `command_changes` says the server sends it.

### The conversation

```
▾ run cargo fmt                                                   ✓ exit code 0
    $ cargo fmt
    exit code 0
    changed 3 files  +14 −9
  src/parse.rs  +2 −2
  @@ -12,3 +12,3 @@
  - for i in 0..lines.len()-1 {
  + for i in 0..lines.len() - 1 {
    … 31 more lines in 3 files
```

- The changes follow the output. One head line counts files and lines, then
  each file has its path and its diff, coloured and highlighted as the diff
  of an edit.
- **Small:** all diffs of a call together show at most 10 lines, or
  `tui.tool_output_lines` when that is less. What is left is one row,
  `… N more lines`, or `… N more lines in M files`.
- **Click:** on that row, or `o` on the call, opens the details view: the
  command, its whole output, then every diff. A click on the summary line
  closes and opens the call as today; `Enter` goes on to the whole entry.
- `tui.tool_preview` decides as for other previews: `none` hides the diffs
  until the call is opened.
- A command that changed files is not put into a tool group (RFC 0043), as
  edits are not: otherwise `Ran 5 commands` would hide the change.
- `/diff` lists these diffs with those of the edits of the last turn, under
  `run` and the command. `y` copies the command and its output, as today.
- `sprcode chat` prints one line below the tool line:
  `changed src/parse.rs +2 −2, src/lib.rs +9 −5, 1 more file`.

### Security

The checklist of `security.md`:

1. **Input and attacker:** the files of the workspace, which a repository or
   the command controls. Only regular files are opened, links are not
   followed, also not one put in a file's place between the walk and the
   read; a FIFO cannot block the server.
2. **What it writes:** only the event in the session's log (`0600`). It
   changes no file and no permission.
3. **Child processes:** none.
4. **Terminal:** paths and diffs are text from outside; control and hidden
   characters are made visible, as in the diff of an edit.
5. **Limits:** the table above.
6. **Project and imported files:** cannot turn it on or widen it.

**Secrets:** a file that `read_file` may not read (`.env`, a `deny` rule) is
never read for this, only named: `protected file`. A rename counts as
protected when either path is. Secrets in the diffs are replaced by
placeholders before the event is sent and saved (RFC 0030).

## Spec changes

- `tools-run.md`, "run_command": what is compared, limits, what is left out.
- `tui-conversation.md`, "Conversation entries", "Tool groups", "Details
  view": the preview, no grouping, `/diff`.
- `tui.md`, "Keys"; `tui-input.md`, `/diff`: commands too.
- `protocol.md`, "Messages": `changes`, the feature.
- `command-chat.md`: the line.
- `security.md`, "Entry points and guards": the row.
- `readme.md`: one sentence.

## Implementation plan

1. **Compare the workspace**
   - Status: todo
   - Files: `src/tools/changes.rs` (new), `src/tools/walk.rs`
   - Result: two walks give the list of changes with diffs.
   - Tests: created, changed, deleted, renamed, mode only, `touch`; binary,
     large and protected files; ignored files; a FIFO and a link in a file's
     place; each limit; a second change within 50 ms. A benchmark by hand on
     a repository of about 50,000 files, its times written here.
2. **Events**
   - Status: todo
   - Files: `src/turn/calls.rs`, `src/events/mod.rs`, `src/protocol/`,
     `src/server/`
   - Result: each foreground command carries its changes; the cache lives
     and goes.
   - Tests: with the scripted provider: `sed -i`, a failed, a timed out and a
     cancelled command; a command that changes nothing has no field; secrets
     hidden; the model's result unchanged; an old log loads;
     `tests/protocol/v1/` still passes.
3. **TUI and chat**
   - Status: todo
   - Files: `src/tui/conversation.rs`, `src/tui/details.rs`,
     `src/command/chat/`
   - Result: the preview, the click, the details view, `/diff`, the line.
   - Tests: frame snapshots of a short and a cut diff, several files and
     notes; a click on the cut row; no grouping; `tool_preview = "none"`; a
     resumed session.
4. **Docs and security review**
   - Status: todo
   - Files: the spec files above, `readme.md`, `CHANGELOG.md`, `todo.md`
   - Result: the specification says what is built; the change is checked
     with the `security-engineer` skill.
   - Tests: none.

## Alternatives

- **`git diff` before and after.** No cache, but only in a Git repository;
  untracked files have no old side, and changes that were there before must
  be taken out again. A commit or checkout in the command moves the base.
- **Watching the files (inotify).** Says which files changed, not what was
  in them before, and needs a new crate and a watch per directory.
- **Copying the workspace before each command.** Simple, but slow and large.
- **Only for commands known to write (`sed -i`, `cargo fmt`).** Cheap, but
  misses scripts, which are the changes one does not expect.
- **The snapshots of RFC 0045 as the store.** They are on disk and synced,
  which is slow for a whole workspace, and hold only what file tools change.

## Open questions

1. How long may the short diff be: 10 lines for the whole call (proposed),
   or 20 as for an edit?
2. Is 64 MiB of memory per active workspace acceptable? Less means more
   files named without a diff in large repositories.
3. Should it have a switch, e.g. `[tools] command_changes = false`? Proposed:
   no, the limits turn it off where it is too slow.

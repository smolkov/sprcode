# Changes by commands in the conversation

- RFC: 0065
- Status: done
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
- Undoing these changes: RFC 0066 does that.
- Telling the model. It gets the same result as today, so no more tokens.
- `sprcode run` and its report.

## Design

### Finding the changes

RFC 0066 records the workspace as a tree before and after each foreground
command. The difference of the two trees is the change; nothing is walked,
read or cached again. The server does not guess from the command line:
`make` or `./fix.sh` can change anything.

- Where nothing is recorded, nothing is shown: no `git`, `[session]
  undo_commands = false`, a session that is not saved, a limit of RFC 0066
  reached, a command that came before the first state was ready.
- A deleted and a new file with the same content are one rename; not empty
  files, which all have the same.
- Trees hold only the executable bit, so other changes of a mode are not
  shown.
- A file that is still there but ignored now was not deleted, and one that
  came into view because an ignore file changed is only named.
- Files that are not in the trees (protected, over 8 MiB, a FIFO) are named
  when their size, time or inode changed.

| Limit | Value | Beyond it |
|-------|-------|-----------|
| One file | 512 KiB | Named: `too large` |
| Diffs of one call | 256 KiB | Named with its line counts: `diff too large` |
| Files named in one call | 200 | `… and 340 files more` |
| Time of the comparison | 1 s, after the 2 s of the state | Named: `not compared` |

Measured on 2027-01-01 with an optimized build, the state after the command
included: one file of 20 lines 14 ms, 200 files of 200 lines 140 ms, 200
files of 10 000 lines, all changed, 1.26 s (144 of them compared).

The diff says what changed **while** the command ran. An edit the user or
another session made in that time is in it too; the server cannot tell them
apart.

### What is sent and saved

The last `tool_call` event of the call gets an optional `changes`:

| Field | Meaning |
|-------|---------|
| `files` | Per file: `path`, `kind` (`created`, `changed`, `deleted`, `renamed` with `from`), `added` and `removed` lines, `diff`, or `note` in place of a diff. |
| `more` | Files left out of the list. |

`note` is `binary`, `too large`, `diff too large`, `protected file`, `not
compared`, `may be older than the command`, `only hidden secrets changed`,
`link, now TARGET` or `mode 644 → 755`; the last one may come with a diff.
The diff has only its hunks, as `path` names the file. The field is missing
when nothing changed. It is saved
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
- **Small:** all files of a call together show at most 10 rows, or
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
   the command controls. Contents come from the trees of RFC 0066, each
   checked against its name; no file of the workspace is opened.
2. **What it writes:** only the event in the session's log (`0600`). It
   changes no file and no permission.
3. **Child processes:** `git cat-file`, as RFC 0066 runs it.
4. **Terminal:** hidden characters in paths are made visible; in diffs the
   client drops them, as in the diff of an edit.
5. **Limits:** the table above.
6. **Project and imported files:** cannot turn it on or widen it.

**Secrets:** a file that `read_file` may not read (`.env`, a `deny` rule) is
in no tree, so it is only named: `protected file`, also when the command
moved or linked it to another name. Secrets are replaced by placeholders (RFC 0030) in both
contents **before** they are compared: in a diff each line of a key has a
`+` before it, and the key would not be found any more. These placeholders
are not put back in what the model writes, as the model never saw them.

## Spec changes

- `tools-run.md`, "Changes of a command": what is compared, limits, what is
  left out.
- `tui-conversation.md`, "Conversation entries", "Tool groups", "Details
  view": the preview, no grouping, `/diff`.
- `tui.md`, "Keys"; `tui-input.md`, `/diff`: commands too.
- `protocol.md`, "Messages": `changes`, the feature.
- `command-chat.md`: the line.
- `security.md`, "Entry points and guards": the row.
- `readme.md`: one sentence.

## Implementation plan

1. **Compare the states**
   - Status: done
   - Files: `src/tools/changes.rs`, `src/session/changes.rs` (new),
     `src/session/worktree.rs`, `src/session/commands.rs`
   - Result: the two states of a command give the list of changes with diffs.
   - Tests: created, changed, deleted, renamed, mode only, `touch`; binary,
     large and protected files; a changed ignore file; a FIFO and a link; each
     limit; a secret of several lines; no `git`.
2. **Events**
   - Status: done
   - Files: `src/turn/calls.rs`, `src/tools/record.rs`,
     `src/session/snapshot.rs`, `src/events/mod.rs`, `src/protocol/`
   - Result: each foreground command carries its changes.
   - Tests: a failed, a timed out and a cancelled command; with the scripted
     provider: a command that changes nothing has no field, the model's
     result is unchanged; an old log loads; `tests/protocol/v1/` still passes.
3. **TUI and chat**
   - Status: done
   - Files: `src/tui/conversation.rs`, `src/text/conversation.rs`
   - Result: the preview, the click, the details view, `/diff`, the line.
   - Tests: frame snapshots of a short and a cut diff, several files and
     notes; a click on the cut row; no grouping; `tool_preview = "none"`; a
     session that is replayed.
4. **Docs and security review**
   - Status: done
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
- **A walk before and after with a cache of old contents in memory**, as the
  draft had it. Works without `git`, but reads the workspace a second time
  and needs 64 MiB per workspace.

## Decided

By the user, on 2027-01-01, with the change to the trees of RFC 0066:

1. **Length:** 10 rows for the whole call.
2. **Switch:** none of its own; `undo_commands = false` turns it off too.
3. **Memory:** no cache any more.
4. **After undo data is gone** (20 turns, 30 days) the diffs stay in the
   session's log and its exports, as those of edits do.

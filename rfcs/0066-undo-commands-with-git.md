# Undo what commands changed: snapshots with Git

- RFC: 0066
- Status: accepted
- Milestone: `todo.md`, "Next milestones", "Undo for commands"
- Spec: [`sessions.md`](../spec/sessions.md), "Undo";
  [`tools-run.md`](../spec/tools-run.md), "run_command";
  [`tui-boxes.md`](../spec/tui-boxes.md), "Undo";
  [`config.md`](../spec/config.md), "Session";
  [`security.md`](../spec/security.md)

## Summary

`/undo` also puts back the files that `run_command` calls changed
(`sed -i`, `cargo fmt`, a script). Before and after each foreground command
the server records the workspace in a Git repository of its own, in the
state directory. The user's `.git` is never written. What the file tools
change is saved as today (RFC 0045).

## Motivation

After a turn with `cargo fmt` or `./fix.sh`, `/undo` puts back the edits of
the file tools, but only names the command. The conversation is back where
it was and the files are not: the user has to find the rest with `git diff`,
among their own changes.

RFC 0045 left this out and named a Git repository apart from the user's as
the way to add it, next to the copies, listed apart in the plan and measured
first. This RFC does that.

## Scope

In:

- Files in the workspace that a foreground `run_command` call created,
  changed, deleted or renamed, also when it failed, timed out or was
  cancelled.
- Regular files, links and the executable bit.

Out:

- Ignored files (`target/`, `node_modules/`), files outside the workspace,
  empty directories.
- What a command did to the user's `.git` (a commit, a branch, the index),
  and any other effect: a package installed, a database, a push.
- Background commands and MCP tools: their changes have no clear end.
- Replacing the copies of RFC 0045. See "Alternatives".
- Redo.

## Design

Everything in this section is a **(proposal)**.

### The repository

`$XDG_STATE_HOME/sprcode/workspaces/<hash of the path>/`, mode `0700`:

| Path | What |
|------|------|
| `path` | The workspace, for the check when it is opened |
| `git/` | A bare repository with SHA-256 objects |
| `index/<session>` | One Git index per session |
| `lock` | Held while something works on the repository |

- The sessions of a workspace share the contents, so a second session does
  not store it again. Its index starts as a copy of the newest one,
  with its time: Git would miss a change made in the second it was written
  if the copy were newer.
- Each recorded state is a tree, kept by a ref
  `refs/sprcode/<session>/<turn>/<n>-before` or `-after`; `n` counts the
  commands of the turn, as some providers use a call id twice. There are no
  commits, so no name or address of the user.
- `refs/sprcode/<session>/last` is on the newest state of the session.
  Without it `git prune` would remove contents that only the session's index
  names, and each later state of the session would fail. It goes with the
  snapshots of the session.
- The object names are SHA-256, so the server can check contents that it
  puts back without a new crate.
- The server writes `config` and `info/attributes` again each time it opens
  the repository.

### Recording a state

1. Walk the workspace as `list_files` does: ignored files and `.git` left
   out, links not followed. Leave out files that `read_file` may not read
   (`.env`, a `deny` rule), files over 8 MiB, what is not a regular file or
   a link, what cannot be opened, and names Git does not take (`.GIT/x`, a
   link `.gitmodules`). These are noted as **not saved**.
2. Remove the paths of the index that the walk did not find with
   `git update-index --force-remove -z --stdin`: Git stops at a path below a
   directory that is a link now. Then give the paths of the walk to
   `git update-index --add --remove --replace -z --stdin`. Git reads only
   files whose size, time or inode changed.
3. `git write-tree`, and `git update-ref` for the result.

Git never searches the workspace itself, so `.gitignore` is read in one
place only, and a nested repository is recorded as plain files.

The state **before** is recorded once the permission question is answered,
the state **after** when the process group has ended. What differs between
the two is the change of the command. So edits the user makes between two
commands do not count as the command's. Edits made **while** it runs do: the
server cannot tell them apart.

With the two refs, the snapshot of the turn gets an entry `command`, in order
with the changes of the file tools: the call, the command, both trees, the
modes of changed files that are neither `644` nor `755`, and the paths not
saved. It is written before the command starts, with the state after still
missing.

`git` runs without a shell, with fixed arguments, at low priority and off
the async threads. Its environment has no `GIT_*` variable of the user and
no provider keys. `GIT_CONFIG_NOSYSTEM=1` and `GIT_CONFIG_GLOBAL=/dev/null`
leave out the user's settings; as Git before 2.32 does not know the second
one, `HOME` and `XDG_CONFIG_HOME` lead nowhere too. Hooks (`update-ref` has
one) and `core.fsmonitor` are off.
`info/attributes` has `* -text -eol -filter -ident -working-tree-encoding`,
which wins over a `.gitattributes` of the workspace: no filter runs and
files are stored byte for byte.

### The first state

The first one reads and stores every file. It is started in the background
with the first turn of a session, not with the first command. A command that
comes earlier waits for it, at most 2 s; then it runs, and is not recorded.
The work goes on for the next command.

Measured on 2026-12-20 with Git 2.47, 8 cores, compression 1, the store in
memory and no `fsync`, on files that may have been cached:

| | 646 files (`sprcode`) | 10,000 files | 50,000 files |
|---|---|---|---|
| First state | 0.4 s | 6.1 s | 22.2 s |
| A later one, nothing changed | 5 ms | 47 ms | 0.2 s |
| On disk | 15 MB | 89 MB | 368 MB |

These are the times of Git alone, with SHA-1 objects. A walk comes on top,
about 0.3 s for 70,000 files, and each command needs two states: about 1 s
per command with 50,000 files.

The whole, as built in step 1: SHA-256 objects, the walk with the rules, the
store on a disk (ext4) with `fsync` in batches, measured twice on 2026-12-29
with 50,000 made-up files:

| | Time |
|---|---|
| First state | 13.1 s, 13.5 s |
| A later one, nothing changed | 0.46–0.65 s |
| A later one, 100 files changed | 0.59 s, 0.80 s |
| The walk alone | 0.38 s, 0.40 s |
| `git prune` | 0.11 s |

A later state stays below 1 s, so the limit for files is 50,000.

### Limits

| Limit | Value | Beyond it |
|-------|-------|-----------|
| Files | 50,000 | Commands of this workspace are not recorded; one notice per session |
| One file | 8 MiB, as in RFC 0045 | Not saved |
| One state, after the first | 2 s | This command is not recorded; after three in a row, none of the session |
| One workspace on disk | 1 GiB | The oldest turns lose their commands; if that is not enough, as for too many files |
| Turns, age | 20 turns, 30 days, as in RFC 0045 | The refs go with the snapshot |

Contents no ref names are removed with `git prune` when a session is deleted,
when the server starts and once a day. When the last session of a workspace
is gone, so is its directory. `update-index`, `write-tree` and `prune` of a
workspace do not run at the same time.

A command is never refused, and waits no longer than these limits, because
of this. When `git` is missing, older than 2.29 or fails, `/undo` works as
today: the plan names the command.

### The plan

`undo_plan` goes through the changes of the turns from the newest to the
oldest, file tools and commands alike, and shows one result per path. Files
that only a command changed have a group of their own, as they may hold an
edit the user made while it ran:

```
Undo 1 turn: "Split the parser into modules"
  put back      src/parse.rs, src/lib.rs
  by commands   cargo fmt: src/main.rs, src/cli.rs, delete src/new.rs
! changed later src/lib.rs — your change since the turn is lost
  stays         git commit -m "Split parser"
[Enter] undo  [Esc] back
```

- **changed later** also covers a file that was changed between two recorded
  changes of the turn: the state before a command is not what the change
  before it left.
- **stays** names commands that were not recorded, with the reason, and
  those that changed nothing in the workspace, as today.
- Every path is listed; the box scrolls. A file that undo deletes says so:
  `cargo fmt: src/main.rs, delete src/new.rs`.
- **cannot be put back** names a file not saved that is different after the
  command, by size, time or inode: `.env — changed by ./setup.sh`.

Two cases are only named and not put back, as it could do harm:

- **The command moved `HEAD`** (`git checkout`, `git pull`, `git rebase`).
  Putting the files of the old branch into the new one would look like a
  large edit. `git commit` moves `HEAD` too, but changes no files.
- **A file seems new, but may be older than the command:** it was among
  the files not saved before, or the command changed an ignore file
  (`.gitignore`, `.ignore`), so ignored files came into view, or it was made
  before the command started (its birth time, else its change time) and no
  file of the state before had its content: `mv ~/x.csv data/`. Undo would
  delete a file of the user, maybe the only copy.

### Applying

The steps and checks of RFC 0045 stay: each path is checked just before it is
changed, the plan goes stale when something changed, and a resume finishes an
`undo.json`. For commands:

- Git's object names are not the SHA-256 of a content, which undo compares.
  The plan reads the contents, one at a time, checks each against its object
  name and notes its hash.
- Directories a command made stay, maybe empty.
- The changed paths come from `git diff-tree -r -z --no-renames`, the old
  contents from `git cat-file`. The server checks each content against its
  object name and writes it as any other file of undo. Git itself never
  writes into the workspace.
- The rules of `write_file` count for a file put back, those of
  `delete_file` for one deleted.
- A file put back keeps the mode it has now, except the executable bit. A
  deleted one gets the mode it had.

### Setting

```toml
[session]
undo_commands = true   # /undo also puts back what commands changed
```

User file only; a change applies to sessions started or resumed after it.
With `false`, nothing is recorded, and the repository goes when no session
uses it.

### Showing changes in the conversation

RFC 0065 (draft) shows what a command changed. It is built after this one
and takes its diff from the two recorded trees, in place of the walk and the
64 MiB cache its draft describes. Where nothing is recorded (no `git`, the
setting off, a limit reached), it shows nothing.

### Security

The checklist of `security.md`:

1. **Input and attacker:** the files of the workspace, with their names and
   `.gitattributes`, which a repository controls. Git gets the paths on its
   standard input, ended by NUL, reads no settings of the workspace, and
   does not go through links. The trees and `undo.json`, which a command
   outside the sandbox could change: every path and content is checked when
   it is put back.
2. **What it writes:** the repository in the state directory; on undo, only
   paths that a command changed, into the workspace, under the rules of now.
   The built-in `deny` for `.git` holds.
3. **Child processes:** `git`, from the `PATH` of the server, as above. No
   hook, filter or other program is started by it.
4. **Terminal:** paths and commands with hidden characters visible. Messages
   of `git` go to the log, not to the user.
5. **Limits:** the table above.
6. **Project and imported files:** cannot turn it on or widen it. An export
   leaves it out, as it does the snapshots.

**Secrets:** this widens an accepted risk of RFC 0045. Until now only files
the model changed were copied; now it is every file that is not ignored,
with any secret in it. Files `read_file` may not read stay out. The copy is
private (`0600`, `0700`), the sandbox shows the state directory empty, the
file tools may not read it, and it goes with the sessions. Without the
sandbox an allowed command can read it, as it can the files themselves. But
a secret the user has deleted from a file stays in the copy until the last
turn that names it is gone, at most 30 days after the session's last turn.

## Dependencies

No new crate. `git` 2.29 or later at run time, optional.

## Spec changes

- `sessions.md`, "Undo": the repository, recording, limits, plan, applying.
- `tools-run.md`, "run_command": what undo takes back.
- `tui-boxes.md`, "Undo": the group `by commands`.
- `protocol.md`: the group in `undo_plan`, the version.
- `config.md`, "Session": `undo_commands`.
- `architecture.md`: the new module.
- `security.md`: the entry point, the wider accepted risk.
- `readme.md`: what `/undo` covers, the setting.

## Implementation plan

1. **The repository**
   - Status: done
   - Files: `src/session/worktree.rs` (new), `src/git.rs`
   - Result: a state is recorded, two are compared, contents are read back,
     old ones are removed.
   - Tests: created, changed, deleted, a link, the executable bit, a file
     that becomes a directory; names with a newline; line ends, `ident`,
     `working-tree-encoding` and a filter in `.gitattributes`; a filter,
     hook and `core.fsmonitor` in the user's settings do not run; `GIT_DIR`
     set; a nested repository; `.env`, an unreadable file and a FIFO do not
     stop the others; each limit; two sessions, one deleted; the user's
     `.git` is the same byte for byte. Times on a disk with 50,000 files, by
     hand, written here. **If a later state takes over 1 s there, the limit
     for files goes down before the next step.**
2. **Recording around commands**
   - Status: done
   - Files: `src/session/commands.rs` (new), `src/turn/calls.rs`,
     `src/tools/record.rs`, `src/session/snapshot.rs`, `src/config/`
   - Result: each foreground command has its two states.
   - Tests: with the scripted provider: `sed -i`, a failed, a timed out and
     a cancelled command; a command before the first state is ready; no
     `git`, an old one, one that hangs; the setting; a crash during the
     command.
3. **Undo**
   - Status: done
   - Files: `src/session/undo.rs`, `src/session/undoing.rs`,
     `src/protocol/`
   - Result: plan and apply with commands.
   - Tests: edit, command, edit of the same file; several turns; an edit of
     the user between two commands; `git checkout` and `git commit` in the
     command; a changed `.gitignore` deletes nothing; a file not saved
     before; a file mode of `600`; a directory replaced by a link to
     `.git/hooks`; a changed object and ref; a crash after each step; old
     snapshots load.
4. **TUI**
   - Status: done
   - Files: `src/tui/view/undo.rs`
   - Result: the group in the box.
   - Tests: frame snapshots with one and several commands, long lists.
5. **Docs and security review**
   - Status: done
   - Files: the spec files above, `docs/sessions.md`, `readme.md`, `CHANGELOG.md`, `todo.md`
   - Result: the specification says what is built; the change is checked
     with the `security-engineer` skill.
   - Tests: none.

## Alternatives

- **Git in place of the copies of RFC 0045.** One store and less code. But
  ignored and protected files are left out, so an overwritten `.env` would
  not come back, and without `git` there would be no undo at all.
- **One state per turn, not per command.** Cheaper, but the user's own edits
  during the turn would be undone as the model's.
- **The user's repository** (`git stash create`, hidden refs). Contents are
  there already and the first state is fast. But it writes into the user's
  `.git`, needs the workspace to be a repository, and a push of all refs
  (`--mirror`) would publish the states.
- **Borrowing the objects of the user's repository** (`alternates`). Saves
  space, but a `git gc` there could remove contents undo needs, and Git
  would read objects that a cloned repository brought.
- **Own copies without Git**, as RFC 0045 stores them. No `git` needed, but
  the index, compression and the comparison would have to be built again.
- **A snapshot of the file system** (Btrfs, ZFS, `overlayfs`). Fast and
  complete, but only on some systems and mostly not without root.

## Changed when accepted

On 2026-12-29, after tests with Git 2.47: the `last` ref, `n` in place of the
call id, removing paths first, names Git does not take, `HOME`, the hashes in
the plan, files made before the command, every path in the box, `delete` in
the group, and that directories stay. `HEAD` of a repository inside the
workspace (a submodule) is not looked at: a checkout there is undone as
plain files.

## Decided

By the user, on 2026-12-20:

1. **On by default:** yes, as `/undo` is expected to bring the files back.
   The price is a private copy of the workspace on disk.
2. **Limit on disk:** 1 GiB per workspace, next to 256 MiB per session for
   the copies.
3. **RFC 0065** is built on this one: this one first, then RFC 0065 without
   a cache of its own. Its diffs need `git`.

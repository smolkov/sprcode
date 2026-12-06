# Rename `codeagent` to `sprcode`

- RFC: 0051
- Status: done
- Milestone: "Rename to sprcode" in [`todo.md`](../todo.md)
- Spec: all files; mainly [`readme.md`](../spec/readme.md),
  [`config.md`](../spec/config.md), [`sessions.md`](../spec/sessions.md),
  [`command.md`](../spec/command.md), [`security.md`](../spec/security.md)

## Summary

The program, the crate, the binary, the GitHub repository and every path,
variable and file name that carries `codeagent` are renamed to `sprcode`.
Data of an existing install (configuration, sessions, log) is moved to the
new places once, on the first start of `sprcode`. The old names of project
directories and environment variables still work for one release, with a
warning.

## Motivation

`codeagent` is a generic word: it says little, is hard to search for, and
is easily confused with other tools. A distinct name is cheaper to change
now, with few users, than after the first public release and RFC 0039
(automatic updates), which would bake the release URL into installed
binaries.

## Scope

In:

- Crate and binary name, `Cargo.toml` metadata, GitHub repository
  `smolkov/sprcode`.
- Paths: user configuration, themes and skills; project `.sprcode/`;
  sessions, log and update state under `$XDG_STATE_HOME/sprcode`; server
  socket under `$XDG_RUNTIME_DIR/sprcode` (fallback `/tmp/sprcode-$UID`).
- Environment variables `SPRCODE_*` (`MODEL`, `THEME`, `TMP`, `LOG`,
  `BUILD_*`) and the `ci/` variables.
- HTTP user agent `sprcode/<version>`, temporary file names
  (`.NAME.sprcode-PID`), the hidden-from-children list in `src/child.rs`.
- Release files: archives, `.deb`, lintian overrides, shell completions,
  checksums, release notes.
- Spec, `readme.md`, `AGENTS.md`, `todo.md`, themes, test snapshots and
  fixtures.

Out:

- `done`, `rejected` and `replaced` RFCs: they are history and keep the old
  name. `draft` and `accepted` RFCs are renamed.
- Any change of behaviour beyond names and the one-time move.
- The session protocol: its messages carry no program name; the protocol
  version is not raised.

## Design

**Names.** Every `codeagent` becomes `sprcode`, `CODEAGENT` becomes
`SPRCODE`, `Codeagent` (types such as `CodeagentResult`) becomes `Sprcode`.
No other wording changes.

**One-time move (proposal).** At startup (`src/startup.rs`), before the
config is read, for each of these pairs:

| Old | New |
|-----|-----|
| `$XDG_CONFIG_HOME/codeagent` (or `~/.config/codeagent`) | `…/sprcode` |
| `$XDG_STATE_HOME/codeagent` (or `~/.local/state/codeagent`) | `…/sprcode` |

if the old directory exists and the new one does not, it is renamed with
one `rename(2)` (same file system, atomic). The log file inside is renamed
to `sprcode.log`. One line goes to stderr and the log: `moved
~/.config/codeagent to ~/.config/sprcode`. If the new directory already
exists, nothing is moved and nothing is merged; a warning names the old
one. A failed rename is reported and the start continues with the new,
empty place: never a crash, never a partial copy.

Sessions keep their ids and files; the saved session format does not
change, so they load unchanged.

**Running server.** The socket is not moved. A `codeagent` server still
running is a different program; the user stops it (`codeagent server
stop`) before the first `sprcode` start. `sprcode` finds no socket at the
new place and starts its own server; the readme says this in the upgrade
note.

**Old project directory (proposal).** If a workspace has `.codeagent/`
and no `.sprcode/`, it is read as before, and the TUI and `sprcode run`
show once per session: `.codeagent/ is read as .sprcode/; rename it`.
Project files are in the user's repository, so `sprcode` never renames
them itself.

**Old environment variables (proposal).** `CODEAGENT_MODEL`,
`CODEAGENT_THEME` and `CODEAGENT_LOG` are read when the `SPRCODE_` one is
unset, with a warning. `CODEAGENT_TMP` is only set for children, so the
child gets `SPRCODE_TMP` only.

**Secrets.** `src/child.rs` hides `.config/sprcode` and, during the
fallback release, `.config/codeagent` from child processes: the old
directory may still hold keys after a failed move.

**Removing the fallback.** The release after the first `sprcode` release
drops the `.codeagent/` and `CODEAGENT_*` fallbacks and the move. A test
that fails on a version number reminds of it.

**Releases.** The GitHub repository is renamed; GitHub redirects the old
URLs, including `releases/download`, so links in old readmes keep working.
RFC 0039 uses `repos/smolkov/sprcode` from the start. Debian package
`sprcode` declares `Replaces: codeagent`, `Conflicts: codeagent`, so
`apt install ./sprcode_….deb` removes the old one.

**crates.io.** A new crate `sprcode`. The old crate `codeagent` is left
as it is; the readme notes the rename.

## Spec changes

- Every spec file: the name, paths and variables.
- `config.md`: `.sprcode/`; the `.codeagent/` fallback and its warning.
- `sessions.md`, "Server" and "Persistence": new paths; the one-time move.
- `command.md`: environment variables and their fallback.
- `security.md`: the hidden-directory list.
- `readme.md` (user docs): install, upgrade note, release section.

## Implementation plan

1. **Crate, binary and code names**
   - Status: done
   - Files: `Cargo.toml`, `Cargo.lock`, `src/**`, `tests/**`, snapshots,
     `themes/`
   - Result: `cargo build` gives `sprcode`; user agent, temp names and
     types renamed; paths and variables still old.
   - Tests: the existing suite, snapshots updated and reviewed.
2. **Paths and the move**
   - Status: done
   - Files: `src/startup.rs`, `src/paths.rs`, `src/server/paths.rs`,
     `src/log.rs`, `src/config/`, `src/child.rs`, `spec/config.md`,
     `spec/sessions.md`, `spec/security.md`
   - Result: new paths; old user directories moved once; `.codeagent/`
     read with a warning.
   - Tests: move into a temp home (old only, both present, rename fails);
     project fallback and its warning; child does not see either config
     directory.
3. **Environment variables**
   - Status: done
   - Files: `src/startup.rs`, `src/config/`, `spec/command.md`
   - Result: `SPRCODE_*`; old names read with a warning.
   - Tests: precedence new over old, warning text, child gets
     `SPRCODE_TMP` only.
4. **Docs**
   - Status: done
   - Files: `spec/*`, `readme.md`, `AGENTS.md`, `todo.md`, `draft` and
     `accepted` RFCs
   - Result: no `codeagent` outside history, fallbacks and the upgrade note.
   - Tests: `ci/test.sh` checks with `grep` that `codeagent` appears only
     in an allow-list (old RFCs, fallback code and its tests, upgrade note).
5. **CI, packaging, repository**
   - Status: done
   - Files: `ci/*`, `.github/`, `.gitlab-ci.yml`, `debian/` files,
     completions
   - Result: release files named `sprcode-*`; `.deb` replaces
     `codeagent`; repository renamed, `origin` updated.
   - Tests: `ci/test.sh`, `ci/deb-test.sh` (install over an old package),
     `ci/crate.sh`; a pre-release tag on GitHub.
## Alternatives

- **No move, read both places.** Two places to look in forever and two
  answers to "where is my config"; rejected.
- **Copy instead of rename.** Leaves a second copy of the API keys on disk;
  rejected.
- **A `codeagent` symlink to `sprcode`.** Keeps the old name alive with no
  end; the `.deb` `Replaces` and the readme note cover upgrades.

## Decisions

Answered by the user before the RFC was accepted:

- `sprcode` is final, also as `.sprcode/` and `SPRCODE_`.
- The GitHub repository is renamed; the GitLab mirror and
  `.gitlab-ci.yml` too.
- The old names work for one release, as proposed.
- The old `codeagent` crate is left as it is: no last version; the
  `sprcode` readme notes the rename. Step 6 is dropped.

## Open questions

- Is the crate name `sprcode` free on crates.io? Checked by the user
  before the first `sprcode` publish.

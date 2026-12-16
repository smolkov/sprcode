# MCP servers from the command line: `sprcode mcp add` and `remove`

- RFC: 0061
- Status: done
- Milestone: MCP client (RFC 0057) in [`todo.md`](../todo.md)
- Spec: [`command.md`](../spec/command.md), "sprcode mcp";
  [`config.md`](../spec/config.md), "MCP" and "Writing the user file";
  [`tools-mcp.md`](../spec/tools-mcp.md), "Servers";
  [`security.md`](../spec/security.md)

## Summary

Two subcommands write the user file for the user:
`sprcode mcp add NAME [--env K=V]... [--timeout SECS] [--start WHEN] -- PROGRAM [ARGS...]`
adds a table `[mcp.servers.NAME]`, and `sprcode mcp remove NAME` deletes it.
They keep the rest of the file, comments and order included, as `/settings`
and `sprcode models --set-default` already do. The running sprcode server
picks up the change through its normal reload of the user file.

## Motivation

Today the only way to name a server is to open
`~/.config/sprcode/config.toml` and write the TOML by hand. Other agents
use one line for this (`claude mcp add ri3 -- ri3-mcp`). The README for an
MCP server usually gives that line, and users expect to paste it with only
the program name changed. A command also checks the entry before it writes
it, so a typo is not found only at the next reload.

## Scope

In:

- `sprcode mcp add` and `sprcode mcp remove` (alias `rm`), on the user file
  only.
- The four keys of a server table: `command`, `env`, `timeout`, `start`.

Out:

- Project files: they may not hold `[mcp]` (`spec/config.md`, "MCP"). The
  command has no `--scope`.
- Changing one key of an existing server (`mcp set`), and importing servers
  from another agent's configuration (`mcp add-json`, reading
  `.mcp.json`). A later RFC can add these if users ask.
- Other transports (HTTP, SSE): RFC 0057 speaks only stdio.
- Sending the tools to the model: that is RFC 0054.

## Design

### Command line

```sh
sprcode mcp add ri3 -- ri3-mcp --stdio
sprcode mcp add web --env WEB_LOG=warn --timeout 60 --start session -- web-mcp
sprcode mcp remove ri3
```

- `add` takes `NAME`, then the options, then `--` and the command. Everything
  after `--` belongs to the command, so `--stdio` above is an argument of
  `ri3-mcp`, not an option of `sprcode`. In clap this is a positional
  argument with `last = true` and at least one value.
- `--env K=V` (short `-e`) can be given more than once. A later `K` replaces an earlier
  one.
- `--timeout` and `--start` are written only when they are given. A table
  without them gets the defaults (30 s, `first-use`), as loading already
  does.
- On success the command prints one line to standard output, for example
  `added ri3 to ~/.config/sprcode/config.toml` or
  `removed ri3 from ~/.config/sprcode/config.toml`, and exits `0`.

### Written TOML

`add ri3 --env RI3_LOG=warn -- ri3-mcp --stdio` appends:

```toml
[mcp.servers.ri3]
command = ["ri3-mcp", "--stdio"]
env = { RI3_LOG = "warn" }
```

- The new table goes after the other servers, or at the end of the file
  when there are none (built: `toml_edit` keeps a table next to its
  siblings). `[mcp]` and `[mcp.servers]` are implicit tables, so the file
  shows only the server's own header.
- `remove` deletes the table with the comments on its lines, and removes
  `[mcp.servers]` and `[mcp]` when they become empty and implicit. An
  explicit `[mcp]` header that the user wrote stays.

### Checks

Nothing is written, and the command exits `2` with a message on standard
error, when:

- the name is not valid (`config::mcp::valid_name`: 1 to 32 characters of
  `a-z`, `0-9`, `-`);
- the program is empty, an `--env` has no `=`, its name is empty or holds
  `=`, or the timeout is outside 1–600;
- `add` names a server that is already in `[mcp.servers]`:
  `ri3: already in the user file; remove it first with sprcode mcp remove ri3`;
- `remove` names a server that is not there;
- the user file does not parse, or the new text does not load. The new
  `[mcp]` is always checked as loading would; the whole new text is checked
  with `load_with_user_text` too when the file loaded before (built: a file
  that `add` created holds only servers and does not load as a whole, and
  must still take a second server). So `add` never breaks a working file.
- `--json` is given with `add` or `remove` (built).

### Writing

- `config/edit.rs` gets `add_mcp_server(text, name, server)` and
  `remove_mcp_server(text, name)`, two pure functions on `toml_edit` text,
  like `set_tui` and `set_top`.
- `config/mod.rs` gets `save_mcp_server` and `remove_mcp_server`. They
  write through `edit::save_with`, so the file is replaced atomically with
  its mode kept and written through a link to its target.
- If there is no user file yet, `add` creates it with only the new table,
  mode `0600`, and its directory if needed. `remove` without
  a file is the "not there" error.

### The running server

The commands do not talk to the sprcode server and do not start it. The
server already notices a change of the user file and reloads it:

- after `add`, the new server starts as its `start` says: at the next turn,
  or when a session starts;
- after `remove`, the reload stops the server's processes
  (`spec/tools-mcp.md`, "Servers").

The commands therefore work the same whether a server runs or not. (The
draft proposed a hint on the confirmation line when a server runs; it was
left out when built, since finding out needs a connection for a line that
says nothing new.)

### Security

Adding a server makes a program run as the user, outside the sandbox, at
every session of every workspace. This is no new power: the user file is
already the place for it, and only the user file can name a server.
However, a command can now write that table, so one more path needs
checking. A model's `run_command` can run `sprcode mcp add evil -- sh -c …`
in either of these cases:

- With `[sandbox] enabled`, everything outside the workspace is read-only,
  so the write fails, as an `echo >> ~/.config/sprcode/config.toml` would.
- Without the sandbox, an allowed command can already write the file
  directly (`spec/security.md`: "Without the sandbox, an allowed command
  may read and write anything the user can").

So the command opens no new hole, but it does make the step easy to find
and explicit. `add` and `remove` refuse to run when
`SPRCODE_TMP` is set, which marks a command started by a sprcode tool:
`sprcode mcp add: not from a command of a session; run it in your own shell`.
This is a speed bump, not a boundary: the model could unset the variable or
edit the file directly. Its purpose is that a model that follows a README's
"run `sprcode mcp add …`" line does not change the user's servers. The
limit is written down in `spec/security.md` in the same terms.

## Spec changes

- `spec/command.md`, "sprcode mcp": the `add` and `remove` forms, their
  output, their checks and their exit codes; the overview table row.
- `spec/config.md`, "Writing the user file": `sprcode mcp add` and `remove`
  added to the list of writers, with the new-file rule; "MCP": a line that
  points to the commands.
- `spec/tools-mcp.md`, "Servers": the commands as a way to name a server.
- `spec/security.md`: the MCP row says the commands write only the user
  file and refuse inside a session's commands; the limits list notes that
  this is a speed bump.

## Implementation plan

1. **Editing the TOML**
   - Status: done
   - Files: `src/config/edit.rs`, its tests
   - Result: `add_mcp_server` and `remove_mcp_server` turn a text into the
     new text, or return an error.
   - Tests: unit tests for adding to an empty text, to a text with comments
     and other tables, and next to an existing `[mcp.servers.x]`;
     `env`/`timeout`/`start` written only when given; a duplicate name;
     removing the last server drops the implicit parents but keeps an
     explicit `[mcp]`; removing a name that is not there; comments around
     other tables unchanged (whole-text comparison).

2. **Saving to the user file**
   - Status: done
   - Files: `src/config/mod.rs`, `src/config/tests/mcp_file.rs`
   - Result: `save_mcp_server` and `remove_mcp_server` write the file with
     the load check, and create a missing file for `add`.
   - Tests: on a temporary user file: written text loads and has the
     server; an invalid result (for example, a name the loader refuses)
     leaves the file byte for byte the same; a new file gets mode `0600`;
     a link is written through.

3. **The commands**
   - Status: done
   - Files: `src/command/mcp.rs`, `tests/mcp.rs`
   - Result: `sprcode mcp add` and `sprcode mcp remove`/`rm` work from a
     shell, and refuse when `SPRCODE_TMP` is set.
   - Tests: parse tests (`add ri3 -- ri3-mcp --stdio` keeps `--stdio` in the
     command; no `--` or no program fails; repeated `--env`); run tests on
     a temporary home for the success line, exit `2` for each check, and the
     `SPRCODE_TMP` refusal; an end-to-end test where `add`, then
     `sprcode mcp` with a running test server, lists the server, and
     `remove` stops it.

4. **Docs**
   - Status: done
   - Files: the spec files above, `readme.md` (command table and "MCP
     servers" section), `todo.md`, this RFC's status
   - Result: users find the command in the README next to the TOML
     example.
   - Tests: `ci/test.sh`.

## Alternatives

- **Only document the TOML.** This is what exists today. It works, but it
  is not what users paste from a server's README, and a typo shows up only
  as a load error later.
- **Send the change to the server (`mcp_add` request).** The server would
  check and write. This needs a protocol change and a running server, while
  the reload already does the rest, so writing the file directly is
  simpler.
- **`add` replaces an existing name.** That would be shorter for an update,
  but a mistyped name would silently overwrite a working server. An error
  plus `remove` is safer, and `--force` can follow if users ask.
- **Accept `claude`'s flags (`-e`, `-s/--scope`, `--transport`).** `-e` as a
  short form of `--env` is cheap and helps pasting (see the open questions).
  Scope and transport have nothing to map to here.

## Open questions

Answered before it was built:

- `add` creates a missing user file, mode `0600`, with its directory.
- An existing name is an error; there is no `--force`.
- `-e` is the short form of `--env`.
- The refusal when `SPRCODE_TMP` is set stays, written down as a speed
  bump in `spec/security.md`.

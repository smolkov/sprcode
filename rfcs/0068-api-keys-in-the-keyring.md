# API keys in the system keyring

- RFC: 0068
- Status: draft
- Milestone: `todo.md`, "Next milestones", "API keys in the keyring"
- Spec: [`config.md`](../spec/config.md), "Provider keys", "Sandbox",
  "Writing the user file"; [`command.md`](../spec/command.md);
  [`agent-loop.md`](../spec/agent-loop.md), "Secrets";
  [`security.md`](../spec/security.md)

## Summary

`sprcode key set anthropic` asks for an API key and saves it in the keyring
of the system: the Keychain on macOS, the Secret Service (GNOME Keyring, KDE
Wallet, KeePassXC) on Linux. The user file only says
`api_key_keyring = true`. The sandbox no longer lets commands reach the
keyring.

## Motivation

Today a key is in a shell profile (`api_key_env`), as plain text in the user
file (`api_key`), or behind a command the user has to find out
(`api_key_cmd`). The first step for a new user is therefore an `export` that
ends up in `~/.zshrc` and in the environment of every program. A desktop has
an encrypted place for this, unlocked at login.

## Scope

In:

- `sprcode key`: save, remove and list; `api_key_keyring` for providers.
- macOS and Linux, all released binaries.
- Hiding the session bus from commands in the sandbox.

Out:

- Entering a key in the TUI. The key would pass through the server's
  protocol; a later RFC, if the command is not enough.
- Adding providers and models with the key: the provider must be in the user
  file.
- The keys of MCP servers, and the GitHub token of RFC 0033; it can use the
  same module.
- An encrypted file of our own where there is no keyring.

## Design

Everything in this section is a **(proposal)**.

### Configuration

```toml
[providers.anthropic]
api             = "anthropic"
api_key_keyring = true
```

User file only, as all providers. At most one of `api_key`, `api_key_env`,
`api_key_cmd` and `api_key_keyring` is set; `false` is as if it were missing.
The entry in the keyring has the service `sprcode` and the provider's name as
the account, so a renamed provider needs its key again.

### The command

```sh
sprcode key [--json]                  # providers and where their keys come from
sprcode key set PROVIDER [--replace]  # ask for the key and save it
sprcode key remove PROVIDER           # also: sprcode key rm PROVIDER
```

- `set` asks `API key for anthropic:` on the terminal, without echo. When
  standard input is not a terminal it reads one line from it, so `pass show
  anthropic | sprcode key set anthropic` works. A key is never an argument:
  arguments are in the shell's history and in the process list.
- White space around the key is removed. An empty key, one with a control
  character, or one over 2048 bytes (the keyrings differ in their limits) is
  refused.
- It saves the key, reads it back and compares, and only then writes
  `api_key_keyring = true` into the user file, as "Writing the user file"
  says. If the file cannot be written, the error says that the key is saved
  and which line to add.
- A provider that has another source is refused with `anthropic has
  api_key_env; use --replace to change it`. With `--replace` that line goes,
  also an `api_key` in plain text. A saved key is replaced without it.
- `remove` deletes the entry, then the line in the file.
- The list has one row per provider: name, source, state (`saved`,
  `missing`, `locked`, `no keyring: REASON`; `set` or `missing` for a
  variable). It never shows a part of a key and opens no unlock window.
- `set` and `remove` refuse when `SPRCODE_TMP` is set, as `sprcode mcp add`
  does. No server is needed.

### Reading the key

`KeySource::Keyring` is read as the output of `api_key_cmd` is: on the first
request, off the async threads, at most 30 s, kept in memory for the session.
A locked keyring shows the system's own unlock window; the 30 s are for it.

- No fallback: if the keyring cannot be read, the request fails with the
  reason and what to do: `provider anthropic: no key in the keyring; run
  sprcode key set anthropic`, or `no keyring here (no D-Bus session); use
  api_key_env or api_key_cmd`. A key is never written anywhere else.
- A server started over SSH or from `cron` may have no session bus. Without
  `DBUS_SESSION_BUS_ADDRESS`, `$XDG_RUNTIME_DIR/bus` is tried.
- After an `Auth` error of the provider the key in memory is dropped, so the
  next request reads a key that was changed in between.
- `sprcode models` and `/status` say `keyring` without reading it. So `no
  key` cannot be shown there for a missing entry; `sprcode key` does.
- Once read, the key is a known value of the redactor (RFC 0030): a key
  without a known format is hidden too.

### What commands can reach

A desktop keyring is unlocked for **all** programs of the user. Tested on
2027-01-01 with GNOME Keyring on a D-Bus session of its own, and with the
main mounts of our sandbox:

| Command of the model | Reads the saved key |
|----------------------|---------------------|
| Without the sandbox | yes |
| In the sandbox as it is today | yes |
| Also with `network = false` | yes: the bus is a socket file |
| With only `DBUS_SESSION_BUS_ADDRESS` unset | yes: the path is known |
| With the socket covered | no |

So the keyring protects the key on disk, in backups and in dotfiles, not from
a command the user allows. The same holds for the other sources: such a
command can read the user file.

- **Sandbox:** the socket of `DBUS_SESSION_BUS_ADDRESS` and
  `$XDG_RUNTIME_DIR/bus`, `$XDG_RUNTIME_DIR/systemd` and
  `$XDG_RUNTIME_DIR/keyring`, and `~/.local/share/keyrings` and
  `~/.local/share/kwalletd` are hidden, also without a saved key. The bus
  also offers to start programs outside the sandbox (`systemd-run --user`),
  so this closes more than the keyring. Commands in the sandbox lose desktop
  notifications, `systemctl --user` and GNOME's SSH agent.
- An abstract socket (`unix:abstract=…`) cannot be hidden by a mount. With
  one, and `network` on, commands in the sandbox are refused, with a message
  that says why.
- **Without the sandbox:** `secret-tool`, `kwallet-query` and the `security`
  subcommands that read secrets become built-in `ask` rules, so that `allow
  run_command(*)` does not cover them. It stops a plain attempt only: a
  script can talk to the bus. An accepted risk in `security.md`.

### The module

`src/keyring.rs`: `get`, `set`, `remove`, `state`, behind a trait, so tests
use a store in memory. The blocking calls of the crate run on a thread of
their own that is left behind when the time is over: an unlock window cannot
be cancelled.

### Security

The checklist of `security.md`:

1. **Input and attacker:** the key from the user's terminal; the answer of
   the keyring, which any program of the user can change. It is checked as
   in `set` and only ever goes into a request header.
2. **What it writes:** one entry per provider, and its lines in the user
   file. A changed `base_url` would send the key elsewhere, as with the other
   sources; only the user file has it.
3. **Child processes:** none. An in-process client needs no helper on the
   `PATH` and no key in arguments.
4. **Terminal:** the key is never printed; errors of the keyring without
   escape sequences.
5. **Limits:** 2048 bytes, 30 s.
6. **Project and imported files:** cannot name a provider or a key source.

## Dependencies

`keyring-core` 1 with one store per system: `apple-native-keyring-store` 1
(`keychain`) and `zbus-secret-service-keyring-store` (`crypto-rust`). The
`keyring` crate itself tells applications to use these. All are MIT OR
Apache-2.0. New crates in our tree, counted on 2027-01-01 against 387 in
`Cargo.lock`:

| | New crates | Needs Rust |
|---|---|---|
| macOS | 2 | 1.85 |
| Linux, store 2.1 (proposed) | 32 | 1.89 |
| Linux, store 1.0 | 53 | 1.88, as we do now |

The Linux store speaks D-Bus in Rust, so the static musl binary should need
no library of the system. **Not yet tested**: step 1 shows it. No new crate
for the input without echo: `nix` has `term` already.

## Spec changes

- `config.md`, "Provider keys": `api_key_keyring`; "Sandbox": the hidden
  places; "Writing the user file": `sprcode key`; "Validation".
- `command.md`: `sprcode key`; `key` of `sprcode models --json`.
- `config-permissions.md`, "Built-in rules": the keyring tools.
- `agent-loop.md`, "Secrets": known values.
- `tui-status.md`: the source `keyring`.
- `architecture.md`: the module.
- `security.md`: the entry point, the accepted risk, the sandbox finding.

## Implementation plan

1. **Hide the session bus in the sandbox**
   - Status: todo
   - Files: `src/child.rs`
   - Result: a command in the sandbox reaches neither keyring nor bus. It is
     of use without the rest, so it comes first.
   - Tests: with `bwrap`: a socket at each place cannot be connected to, with
     and without the variable; an abstract address is refused; the scratch
     directory still works.
2. **The module and the crates**
   - Status: todo
   - Files: `src/keyring.rs` (new), `Cargo.toml`, `ci/`
   - Result: a key is saved, read and removed.
   - Tests: the store in memory: missing, locked, slow, no keyring. By hand:
     the musl binary with GNOME Keyring and KDE Wallet, macOS. `ci/audit.sh`;
     size of the binary before and after, written here. **If the musl binary
     does not work, the RFC goes back to draft.**
3. **Configuration and requests**
   - Status: todo
   - Files: `src/config/`, `src/provider/remote.rs`, `src/secrets/`
   - Result: a provider with `api_key_keyring` works in sessions, `run` and
     `commit`.
   - Tests: two sources are an error; a project file cannot set it; the key
     is hidden in results; read again after an `Auth` error; each message.
4. **The command**
   - Status: todo
   - Files: `src/command/key.rs` (new), `src/config/edit.rs`, `src/cli.rs`
   - Result: `sprcode key`, `set`, `remove`.
   - Tests: comments of the file kept; `--replace` for each source; a key
     over standard input; refused with `SPRCODE_TMP`; no output has the key;
     a file that cannot be written.
5. **Docs and security review**
   - Status: todo
   - Files: the spec files above, `readme.md` (quick start),
     `docs/configuration.md`, `docs/security.md`, `CHANGELOG.md`, `todo.md`
   - Result: the quick start uses `sprcode key set`; the change is checked
     with the `security-engineer` skill.
   - Tests: none.

## Alternatives

- **`api_key_cmd` with `secret-tool` or `security`, and only a guide.**
  Works today without new code or crates. But `secret-tool` is often not
  installed, and the user has to get two command lines right.
- **Calling those programs from `sprcode key`.** No crate, but the same
  missing program. On macOS the entry would belong to `security`, so any
  command that calls it could read the key without a question.
- **The `keyutils` of the Linux kernel.** Few crates and no desktop, but the
  key is gone after a restart.
- **An encrypted file.** Needs a passphrase at each start of the server, or
  a key next to it, which protects nothing.
- **Falling back to the user file.** The user would believe the key is in
  the keyring. Refused instead.

## Open questions

1. Is raising the minimum Rust version from 1.88 to 1.89 fine, to add 32
   crates instead of 53? Proposed: yes.
2. Are 32 more crates on Linux worth it at all, next to the first
   alternative? Proposed: yes, for the first steps of a new user.
3. Should step 1 be built at once, as a fix of its own? Proposed: yes; the
   sandbox lets commands reach the bus today, whoever put a secret there.
4. macOS ties an entry to the program that made it. The binaries are not
   signed by `ci/`, so each update may ask again for access. To test in step
   2; is it acceptable until they are signed?
5. Is the command enough, or should `/key` in the TUI be part of this?
   Proposed: the command first.

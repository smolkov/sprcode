# Permissions and security

## Permissions

Every tool call of the model is allowed, asked about or denied. By default
reading is allowed, and changing files and running commands ask. Moving
and deleting have tools of their own, `move_file` and `delete_file`, so
they are checked by path (in the `edit` group) rather than as `mv` and `rm`
commands. `fetch_url` reads web pages as text; it asks for each host,
rules name hosts (`fetch_url = ["docs.rs", "*.github.com"]`), and local
or private addresses are reached only when a rule names the exact host
(`fetch_url(localhost)`). Rules in `[permissions]` change that, grouped by
action; each key is a tool or a group (`read`, `edit`, `web`):

```toml
[permissions.allow]
run_command = ["ls", "cat", "cargo build", "cargo test", "git status", "git diff"]
edit        = ["src/**", "tests/**"]

[permissions.ask]
run_command = ["git push"]

[permissions.deny]
run_command = ["rm", "sudo", "git push --force"]
read        = [".env*", "secrets/**"]
```

### How rules match

Command patterns match the first words of each command: `git push` also
matches `git push origin main`, and `rm` denies every `rm`, also through
`sudo`, `xargs` or `sh -c`. A command with several parts (`a && b`, pipes,
`$( )`) is checked part by part, and redirections like `> file` are checked
as writes. Nothing outside the workspace (and `extra_dirs`) is ever read or
written. Details, exceptions (`except`) and messages for the model:
[`spec/config-permissions.md`](../spec/config-permissions.md).

### Saved answers

When you answer `a` (always), the rule holds for this session. With `←` /
`→` (in `sprcode chat`: the number after the rule) you can save it instead:

- **this workspace:** later sessions in this directory do not ask;
- **everywhere:** later sessions in every directory do not ask (only for
  commands and web hosts, not for paths).

"This session" is the default every time. Rules that would allow every
command or any program (`run_command(*)`, `sh`, `sudo`, `python3 -c`,
`env node`, …) are not saved; write them into `config.toml` if you mean it. Your `deny` and
`ask` rules still win over saved rules.

Saved rules are kept in `permissions.toml` next to `config.toml`; only
`sprcode` writes it. See and remove them with `/permissions` (select a
rule, `Delete`) or on the command line:

```sh
sprcode permissions                          # saved rules of this directory
sprcode permissions --all                    # of every directory
sprcode permissions remove 'run_command(cargo test)'
sprcode permissions remove 'fetch_url(docs.rs)' --everywhere
```

A saved rule allows a command, not what it does: after a `git pull`, a
saved `./deploy.sh` runs the new script. Keep `permissions.toml` out of
dotfiles you share, since it names your directories. `saved = false` in
`[permissions]` turns saved rules off. Details:
[`spec/config-permissions.md`](../spec/config-permissions.md), "Saved rules".

### Secret files

Out of the box, `sprcode` keeps well-known secret files from the model:
`.env` and `.env.*` (not `.env.example` and the like), key files (`*.pem`,
`*.key`, `*.p12`, `*.pfx`, `id_rsa`, …), `.netrc` and `.pgpass`. They are
not read, listed or searched, and an allowed command that names one, such
as `cat .env`, asks first. No `allow` rule or `--yes` passes them; to let
the model read one, add it to `builtin_except` in your own config file:

```toml
[permissions]
builtin_except = ["deploy/certs/*.pem"]
```

### Built-in guards

Two more kinds of built-in rules guard against code that runs later or
around a rule:

- Files in `.git/` are never written by the model's file tools or
  redirections: a hook or `core.fsmonitor` there would make `git` run
  commands without asking. `git` commands still work.
- Options that run another command ask, even when the command is allowed:
  `find -exec`, `git -c`, `git config`, `rg --pre`, `tar --to-command`,
  `rsync -e`, `ssh -o` and the like. So `allow run_command(find)` does not
  allow `find . -exec sh -c '…' ;`. `builtin_except = ["git config"]`
  lifts one of them.

## Protection of keys and terminal

Commands and language servers never get your provider keys
(`ANTHROPIC_API_KEY`, `GEMINI_API_KEY`, the `api_key_env` of each
provider, …): an allowed `cargo test` runs the repository's code. A project
whose own tests need one keeps it with `[run_command] keep_env =
["OPENAI_API_KEY"]`.

Text from the model and from tools reaches your terminal without escape
sequences, so it cannot write your clipboard or overwrite a question;
questions show hidden characters as `⟨U+202E⟩` instead. An imported
session brings no "always" rules, active skills or queued messages along,
and requests to a provider never
follow a redirect.

## Sandbox

On Linux, commands can also run in a sandbox (needs `bwrap`, from the
`bubblewrap` package):

```toml
[sandbox]
enabled = true
network = false          # optional: no network for commands
hide = ["~/.kube"]       # more places that are empty inside
```

Then a command can write only in the workspace, the scratch directory and
`extra_dirs` with write access; `~/.ssh`, `~/.aws`, `~/.gnupg`,
`~/.netrc` and `sprcode`'s own files are empty inside. Questions say
`in sandbox`. Without `bwrap` the command fails rather than run
unprotected. The threat model, what is guarded and what is not:
[`spec/security.md`](../spec/security.md).

## Check your binary for advisories

Release binaries carry the list of their dependencies, so you can check
your installed `sprcode` against advisories published since its release:

```sh
cargo install cargo-audit
cargo audit bin "$(command -v sprcode)"
```

The dependencies are checked against the RustSec database on every push,
daily, and before every release; how a finding is handled is in
[`spec/security.md`](../spec/security.md), "Dependency advisories". `ci/audit.sh` runs the same
check locally.

## Secret redaction

Before anything goes to the model, `sprcode` replaces API keys, tokens,
passwords and private keys with placeholders like `[secret: github token
#81c0]`: in your messages, in file contents and command output, in the
prompt and in the diff for `sprcode commit`. It knows your providers'
keys and secret-looking environment variables (`*_TOKEN`, `*_KEY`, …),
the formats of common keys, and random values after names like
`password =`. The model, the saved session and the log never get the
value. When the model edits a file that holds one, the value is kept;
commands never get it. Tool lines and the status view say how many were
hidden.

Detection cannot find every secret; keep secret files denied (see
[Secret files](#secret-files)). Settings, user file only for the switches:

```toml
[secrets]
assignments = false            # only known values and key formats
values_env = ["MY_SERVICE_TOKEN"]
patterns = ["acme_[a-z0-9]{32}"]
allow = ["sk-test-not-a-real-key-000000000"]
```

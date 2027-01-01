# Configuration: permissions

What may run without asking: tool defaults, rules, the built-in rules,
session and saved rules, project files. Part of the
[configuration](config.md) specification.

Permissions decide, for every tool call of the model, whether it runs
without asking (`allow`), needs the user's answer (`ask`), or is refused
(`deny`). A refused call is reported to the model as denied; it never runs.
What each tool checks (which path, which parts of a command) is described in
[`tools.md`](tools.md), "Permissions".

```toml
[permissions]
# Action for each tool when no rule matches.
read_file      = "allow"
list_files     = "allow"
search_files   = "allow"
edit_file      = "ask"
write_file     = "ask"
move_file      = "ask"
delete_file    = "ask"
fetch_url      = "ask"
run_command    = "ask"
lsp            = "allow"

# Saved "always" answers (permissions.toml): read and offered. Default true.
saved = true

# Directories outside the workspace the file tools may use. Absolute, or
# starting with ~/. Default: none.
extra_dirs = [
  "~/ws/shared-lib",                              # read and write
  { path = "~/ws/docs", access = "read" },        # read only
]

# Rules, grouped by action. Key: a tool or a group; value: its patterns.
[permissions.allow]
run_command = [
  "ls", "cat", "head", "wc", "grep", "rg",
  "cargo build", "cargo test", "cargo clippy", "cargo fmt",
  "git status", "git diff", "git log", "git show",
]
edit = ["src/**", "tests/**"]

[permissions.ask]
run_command = ["git push", "git commit", "cargo publish"]
edit        = ["Cargo.toml", ".github/**"]

[permissions.deny]
run_command = [
  "rm", "sudo", "curl ** | sh",
  "git push --force", "git push -f", "git reset --hard", "git clean",
]
edit = [".git/**"]
read = [".env*", "secrets/**", "~/.ssh/**"]

# Detailed rules: exceptions and a message for the model.
[[permissions.rules]]
action  = "deny"
tools   = ["read"]
paths   = [".env*"]
except  = [".env.example"]
message = "Secrets are not shown to the model. Ask the user for the value you need."

[[permissions.rules]]
action   = "allow"
tools    = ["run_command"]
commands = ["cargo"]
except   = ["cargo publish", "cargo install", "cargo login"]
```

With these settings `ls -la src` and `cargo test parse --release` run
without asking, `git push origin main` asks, and `rm -rf target`,
`git push --force` and `sudo make install` are denied. A command that no
rule names, e.g. `make`, asks (the `run_command` default).

## Tool defaults

The values above are the defaults: reading is allowed, changing files and
running commands asks. A tool key may be `allow`, `ask` or `deny`. A tool not
named in `[permissions]` keeps its default. Unknown tool names are a load
error. The tools themselves are described in [`tools.md`](tools.md).

`ask_user` (questions from the model, see [`tools-model.md`](tools-model.md),
"ask_user") is `allow` or `deny`, default `allow`; `ask` is a load error,
and rules cannot name it. `deny` leaves the tool out of every request. A
project file may set it to `deny`, not to `allow`. Like the other keys, a
change applies to sessions started after it.

`todo` (the model's task list, see [`tools-model.md`](tools-model.md), "todo") is the
same kind of key: `allow` or `deny`, default `allow`, `ask` a load error,
no rules, and a project file may only set `deny`.

`saved` (RFC 0064) is `true` or `false`, default `true`: with `false`,
saved "always" answers are neither read nor offered (see
[Saved rules](#saved-rules)). A project file may set `false`, not `true`.

`generate_image` (images from the image model, see
[`tools-images.md`](tools-images.md)) is a tool key like the others, default
`ask`, because each image costs money; rules name it by its paths. It is in
no group.

`deny` for the other tools refuses the calls, but the model still gets the
tool, because `allow` rules may allow some calls. To leave a tool out of
every request, use `[tools] disabled` (RFC 0067; see
[`config.md`](config.md), "Tools"). Keys and rules for a disabled tool stay
valid and do nothing.

## Tool groups

A rule may name a group instead of a tool; it then applies to every tool of
the group. Groups are only allowed in rules, not as tool keys.

| Group | Tools |
|-------|-------|
| `read` | `read_file`, `list_files`, `search_files`, `lsp` |
| `edit` | `edit_file`, `write_file`, `move_file`, `delete_file` |
| `web` | `fetch_url` |

`generate_image` is in no group: `edit` rules do not allow it
(RFC 0047).

So `read = ["secrets/**"]` in `[permissions.deny]` keeps files below
`secrets/` out of reading, listing, searching and language server questions
alike.

## Rules

Rules are written in one of two forms:

- **By action:** the tables `[permissions.allow]`, `[permissions.ask]` and
  `[permissions.deny]`. Each key is a tool or a group, each value a list of
  patterns. `"**"` as a path pattern, or `"*"` as a command pattern,
  matches every call of the tool.
- **Detailed:** a `[[permissions.rules]]` table, for exceptions and
  messages:

  | Key | Required | Meaning |
  |-----|----------|---------|
  | `action` | yes | `allow`, `ask` or `deny`. |
  | `tools` | yes | Tool names and groups, at least one. Only file tools, only `run_command`, or only `fetch_url`. |
  | `paths` | no | Path patterns, for file tools. Omitted: every path. |
  | `commands` | no | Command patterns, for `run_command`. Omitted: every command. |
  | `hosts` | no | Host patterns, for `fetch_url`. Omitted: every host. |
  | `except` | no | Patterns of the same kind; when one of them matches, the rule does not apply. |
  | `message` | no | For `deny`: sent to the model with the denial. For `ask`: shown in the question and sent to the model if the user denies. Not allowed for `allow`. |

A rule matches a call when its tool is one of its tools, one of its patterns
matches (or it has none), and none of `except` matches. Each pattern in the
action tables is a rule of its own: `run_command = ["rm", "sudo"]` in
`[permissions.deny]` is the same as two detailed rules with
`action = "deny"`, `tools = ["run_command"]` and `commands = ["rm"]` or
`["sudo"]`.

Rules are shown, in questions, denials, `/permissions` and logs, in the
notation `ACTION TOOL(PATTERN)`, e.g. `deny run_command(rm)` or
`ask edit(Cargo.toml)`.

### Path patterns

For `read_file`, `list_files`, `search_files`, `edit_file`, `write_file`,
`move_file`, `delete_file`.
Patterns match the resolved path (see [`tools.md`](tools.md), "Paths").

| Pattern | Matches |
|---------|---------|
| Without `/`, e.g. `.env*`, `*.pem` | The file or directory name, in any directory (like `.gitignore`). |
| With `/`, e.g. `src/**`, `docs/*.md`, `./Cargo.toml` | The path relative to the workspace; a leading `./` is dropped, so `./Cargo.toml` is only the file in the workspace itself. Never matches a path outside it. |
| Starting with `/` or `~/`, e.g. `~/.ssh/**` | The absolute path; this is how paths in `extra_dirs` are matched. `~` is expanded in patterns. |

Glob syntax: `*` any characters within one path segment, `**` any number of
segments, `?` one character, `[abc]` one of the characters, `{a,b}`
alternatives. `DIR/**` also matches `DIR` itself, and `./**` the whole
workspace. A pattern that matches a directory also matches everything in
it, so `secrets` or `docs/private` cover the files below them. Matching is
case-sensitive. A trailing `/` is not allowed. **(assumption)**

A path in an extra directory is matched by name patterns against its path
below that directory, and by absolute patterns; relative patterns never
match it.

### Host patterns

For `fetch_url` (RFC 0046). A pattern is a host, without scheme, path or
port: `docs.rs`, `127.0.0.1`, `[::1]`. `*.github.com` matches the
subdomains of `github.com` (`raw.github.com`, `a.b.github.com`), not
`github.com` itself; `*.` is the only wildcard, and only at the start of a
name. Matching ignores case and a trailing `.`; an international name
matches in its ASCII form (`bücher.example` and `xn--bcher-kva.example`
are the same). The port of a URL does not count.

A rule whose pattern is exactly the host, without `*.`, also lets
`fetch_url` reach that host on a local or private address; see
[`tools-web.md`](tools-web.md), "fetch_url". A rule naming a host the
model may reach without asking also lets the model send that host
anything in the URL: allow hosts you trust.

### Command patterns

For `run_command`. A command line is first split into its parts (see
[Commands with several parts](#commands-with-several-parts)); each part is
matched on its own, word by word. **(assumption)**

- The part is split into words like the shell does: quotes and backslashes
  are removed, so `git commit -m "fix parse"` has the words `git`, `commit`,
  `-m`, `fix parse`. The pattern is split the same way.
- A pattern matches when its words match the **first** words of the part.
  Further words are allowed: `git push` matches `git push`,
  `git push origin main` and `git push --force`; `rm` matches every `rm`
  command. It does not match `git status` or `rmdir`.
- Each pattern word is a glob over one word: `*` any characters, `?` one
  character, `[abc]`, `{a,b}`. So `ls*` matches `ls`, `lsof` and `lsblk`;
  `cargo {build,check}` matches both subcommands; `*` alone matches every
  command.
- The word `**` matches any number of words, also none, so a pattern can
  name words further on: `git ** --force` matches `git push origin --force`;
  `find ** -delete` catches that use of `find`. Options that run another
  command (`find ** -exec`, `git ** -c`, …) are built-in `ask` rules (see
  [Built-in rules](#built-in-rules)).
- For `deny` and `ask` rules, the first word also matches by its file name:
  `rm` denies `/bin/rm` and `./rm`. `allow` rules match the command as
  written, so `ls` does not allow a script `./ls` in the repository. A
  pattern whose first word contains `/` matches only that path.
- Variable assignments before a command (`RUST_LOG=debug cargo test`) are
  words too. They are skipped for `deny` and `ask` rules, so `rm` still
  denies `FOO=1 rm -rf x`; an `allow` rule matches only if it names them
  (`RUST_LOG=* cargo test`).
- Wrappers that run another command — `sudo`, `doas`, `env`, `command`,
  `builtin`, `exec`, `nice`, `nohup`, `time`, `timeout`, `xargs`, `watch`,
  `setsid`, `stdbuf`, `ionice` — are looked through for `deny` and `ask`
  rules: every word after the wrapper is tried as the start of the wrapped
  command, so `sudo -u root rm -rf /`, `timeout 10 rm x` and `xargs rm` are
  denied by `rm`, whatever options the wrapper has. An `allow` rule must
  match the part as written, so `ls` does not allow `sudo ls`.
- `sh -c`, `bash -c`, `zsh -c`, `dash -c` and `ksh -c` (also with joined
  flags such as `-ec`, flags with `+` such as `+x`, and options with a
  value before `-c`: `-o posix`, `-O extglob`, `--rcfile FILE`,
  `--init-file FILE`) with a literal string: the string is split and
  checked like a command line of its own, and the shell part itself only
  against `deny` and `ask` rules. With anything else (a variable, a
  substitution, `-oc` where it is unclear which word is the string) the
  part asks.
- A command name that is only known when the command runs (`$CMD x`,
  `` `which ls` ``) asks, unless a `deny` or `ask` rule matches the part.
- A word that is only known when the command runs — a variable
  (`$X`, `${X:--exec}`), a substitution (`$(printf -- -exec)`) or a brace
  expansion (`{-exec,}`, `{1..3}`; bash does it, `dash` does not) — may
  stand for any word of a `deny` or `ask` pattern. If such a rule could
  match that way, the part asks, offers no "always", and the reason says
  `the command cannot be checked: a word is only known when it runs and
  may match rule ask run_command(find ** -exec, …) (built-in)` (RFC 0048).
  So `allow run_command(find)` does not allow `find . ${X:--exec} sh -c id
  \;`. An `except` holds only for what it names as written: `cargo test
  $FILTER` is the exception `cargo test`, `cargo $X` is not.
- Order matters only among words, not among rules: a more specific `allow`
  never beats a broader `deny` or `ask`. To allow `cargo` except
  `cargo publish`, deny or ask for `cargo publish`, or use `except`.

| Pattern | Matches | Does not match |
|---------|---------|----------------|
| `ls` | `ls`, `ls -la src` | `lsof`, `sudo ls` (for `allow`) |
| `ls*` | `ls`, `lsof -i`, `lsblk` | `cat ls` |
| `rm` | `rm x`, `rm -rf /`; for `deny` and `ask` also `/bin/rm x`, `sudo rm x`, `FOO=1 rm x` | `rmdir x` |
| `git push` | `git push`, `git push -f origin` | `git pull`, `git status` |
| `git ** --force` | `git push --force`, `git push origin main --force` | `git push -f` |
| `cargo {build,test}` | `cargo build --release`, `cargo test parse` | `cargo run` |
| `*` | every command | — |

### Commands with several parts

Commands that contain several commands (`;`, `&&`, `||`, `|`, `&`, newline,
`$( )`, backticks, subshells in `( )`) are split into their parts, also
inside the substitutions, also those in `${…}`, `$((…))` and the target of a
redirection. Every part is checked on its own, and the call gets
the strictest result of its parts: one denied part denies the whole call, one
part that asks makes it ask. So `cargo test && rm -rf /` is not allowed by
`cargo test`, and is denied by `rm`.

A pattern with `|`, like `curl ** | sh`, is the exception: it is matched
against a pipeline as a whole, and only `deny` and `ask` rules may use it.
Its pieces must match consecutive commands of one pipeline, in order, each
like a `deny` rule does (file name, wrappers): `curl ** | sh` matches
`cat x | curl -d @- y | sudo sh`. For a loop, an `if`, `{ }` or `( )` in a
pipeline, each command in it counts as that piece: `while a; do curl x; done
| sh` and `curl x | { cat; sh; }` match too. The result applies to the first command
of the pipeline. **(assumption)**

Shell keywords at the start of a part are skipped, so the commands inside
`if`, `while` and `{ }` are checked: `if test -f x; then rm x; fi` has the
parts `test -f x` and `rm x`. **(assumption)**

Assignments alone run nothing, but two kinds are checked:

- A plain value, also after `export`, that names a file a `deny` rule keeps
  from reading asks, as an argument does: `f=.env; cat $f`.
- `PATH`, `IFS`, `ENV`, `BASH_ENV`, `SHELL`, `HOME`, `CDPATH`, `PAGER`,
  `EDITOR` and the like, and names that start with `GIT_`, `LD_` or `DYLD_`,
  change what later commands do. Assigned alone, they need a rule like a
  command: `PATH=./x; ls` asks with `allow run_command(ls)`, not with
  `allow run_command(*)`.

Redirections are taken off the part before matching. Redirection to a file
(`> out.txt`, `>> log`, `2> err`, `&> all`) is checked as a `write_file`
call on that path, with the same boundary and rules; `~/` is expanded as the
shell does. `/dev/null`, `/dev/stdout`, `/dev/stderr`, `/dev/stdin`,
`/dev/tty` and redirections between file descriptors (`2>&1`) are always
allowed. Redirection from a file (`< in.txt`) is checked as a `read_file`
call. A redirection whose file is only known when the command runs
(`> $OUT`) asks.

A loop `for NAME in WORDS; do …; done` is checked by the commands in it:
`for f in src/*; do rm "$f"; done` is denied by `rm`.

- Substitutions in `WORDS` are checked like others. A plain word there that
  names a file a `deny` rule keeps from reading asks, as an argument does:
  `for f in .env; do cat $f; done`.
- `$NAME` is a word only known when the command runs (see [Command
  patterns](#command-patterns)), so `for c in rm ls; do $c x; done` asks.
- It asks without `in`, with a pipe or file into the loop, without its `do`
  or `done`, and when `NAME` has more than one letter and no lower-case one
  (`PATH`, `GIT_PAGER`): it may change what later commands do.

A here document is supported when its marker is quoted (`<<'EOF'`,
`<<"EOF"`, `<<\EOF`, also `<<-`) and made of letters, digits, `_`, `-` and
`.`: the shell then hands on the text as it is. The command is checked
without the text, so `python3 - <<'EOF'` is `python3 -`. The text is not
checked, so:

- the line asks when a shell, or a command that runs what it reads (`xargs`,
  `ssh`, `source`, …), is anywhere in it: `cat <<'EOF' | sh`;
- when the command asks by default, there is no "always": it would allow
  every later text;
- it asks inside `$( )`, backticks or `( )`, and when the line with the `<<`
  goes on after its end (a quoted line break).

If a command cannot be split safely, it asks, and the question says why; a
`deny` rule that matches the start of the text still denies. Not split
safely are: here documents and `for` loops other than the above, `case`,
`select`, `function`, `coproc`, `eval`, `trap`, function definitions,
unbalanced quotes, parentheses or backticks, and what shells read in
different ways: quotes or braces in `${…}`, quotes in `$((…))`, `$((` without
`))`, `\'` in `$'…'`, and quotes or backslashes around the end of backticks. **(assumption)**

## Checking order

For a call:

1. Paths outside the workspace and `extra_dirs` are denied, whatever the
   rules say. Paths are resolved first (`..`, symbolic links), so a rule
   cannot be passed by spelling the path differently. `edit_file`,
   `write_file`, `move_file`, `delete_file` and redirections into an
   `extra_dirs` entry with
   `access = "read"` are denied the same way.
2. If any `deny` rule matches: deny.
3. If any `ask` rule matches: ask.
4. If any `allow` rule matches, including rules the user added in the session
   and saved rules (see below): allow.
5. Otherwise the tool's default action.

The built-in rules (see below) are checked with the others, in step 2.
So are the rules of the session's agent ([`agents.md`](agents.md),
"Permissions"), with the source `agent NAME` and its file and line: an
agent's `allow` never overrides a `deny` or `ask` of a file, and an agent's
`deny` and `ask` win over every `allow`. Agent files in the workspace
follow the rule of project files below: only stricter.

Rules from the action tables and detailed rules, and the rules of the user
and the project file, are all checked together; their order in the files does not matter. To make an
exception to a `deny` or `ask` rule, use `except`: an `allow` rule never
overrides them.

The rule that decided is kept with the decision, with its source (file and
line, "session", "saved (workspace)", "saved (everywhere)" or "built-in"). The permission prompt shows why it asks, e.g.
`asks: rule ask edit(Cargo.toml) (config.toml:31)` or `asks: default for
edit_file`; a denial tells the model which rule denied (see
[`tools.md`](tools.md), "Denied and cancelled calls"). `/permissions` lists
all rules with their source, the built-in rules too (see
[`tui-boxes.md`](tui-boxes.md), "Permissions").

A `run_command` part that would be allowed (by a rule or by the default)
asks instead if one of its plain arguments names a file inside the
workspace or `extra_dirs` that a `deny` rule keeps from reading, e.g.
`cat .env`. A plain argument is a word after the command name that does not
start with `-` and is not built at run time. It asks rather than denies,
because a word is not always a path (`grep .env README.md` searches for
the text). The prompt says `asks: .env is denied for reading by rule deny
read(.env*) (config.toml:12)` and offers no "always": no rule can make the
call allowed. Globs (`cat .e*`), directories (`grep -r KEY .`) and options
(`--file=.env`) are not caught; limiting what commands read needs a
sandbox (open question 5 in [`readme.md`](readme.md)).

## Built-in rules

`sprcode` ships `deny` rules for secret files, for `.git`, for its own
state directory and for the file of saved rules, and `ask` rules for command options that run another command (RFC 0010, RFC 0035).

Three `deny` rules for the `read` group are for files whose content is
almost always a secret:

| Rule | Patterns | Except |
|------|----------|--------|
| environment files | `.env`, `.env.*` | `.env.example`, `.env.sample`, `.env.template`, `.env.dist` |
| key files | `*.pem`, `*.key`, `*.p12`, `*.pfx`, `id_rsa`, `id_ecdsa`, `id_ed25519` | |
| credential files | `.netrc`, `.pgpass` | |

The patterns have no `/`, so they match the name in any directory of the
workspace and of `extra_dirs`. Files outside them are denied anyway.

They are `deny` rules like any other: an `allow` rule, a session rule or
`--yes` cannot pass them, and listing and searching leave the files out.
Their source is shown as `built-in`, and the model gets this message with
the denial:

```
this file usually holds secrets and is not shown to the model. Ask the
user for the value you need; the user can add the path to
permissions.builtin_except.
```

The user file can make exceptions with `builtin_except`, a list of path
patterns added to the `except` of every built-in rule:

```toml
[permissions]
builtin_except = ["deploy/certs/*.pem", ".env.test"]
```

It lifts only the built-in rules: a `deny` rule of the user or project
file on the same path still denies.

A `deny` rule for the `edit` group and `generate_image` (RFC 0047)
protects git's own files (RFC 0035):

| Rule | Patterns |
|------|----------|
| git directory | `.git`, `.git/**`, `**/.git/**` |

Hooks in `.git/hooks` and settings like `core.fsmonitor` or
`core.hooksPath` in `.git/config` make `git` run commands later, outside
any permission check. So `edit_file`, `write_file`, `move_file`,
`delete_file`, `generate_image` and redirections
(`echo x > .git/config`) may not write there, whatever `allow` rule
matches; `.git` alone also covers the `.git` file of a submodule or
worktree, which names the git directory. Reading stays allowed, and `git`
commands change `.git` as they mean to, behind their own rules. The model
gets: `files in .git change how git runs; use git commands instead, or ask
the user.` `builtin_except` lifts it for a path, e.g.
`".git/info/exclude"`.

A `deny` rule for the `read` and `edit` groups and `generate_image` covers
the state directory (`$XDG_STATE_HOME/sprcode`, RFC 0045): saved sessions,
the log, and the copies of files that undo keeps (also of the whole
workspace, RFC 0066), whose names do not say what is in them. It matters when the state directory lies in the workspace,
as when that is the home directory. `builtin_except` does not lift it. The
model gets: `sprcode keeps its saved sessions there; they are not for the
model.`

A `deny` rule for the `edit` group and `generate_image` covers the file
of saved rules, `permissions.toml` next to the user file (RFC 0064): a tool
that may write anywhere in the home directory still cannot save a rule for
later sessions. Reading it stays allowed. `builtin_except` does not lift
it. The model gets: `sprcode keeps the user's saved permission answers
there; only the user changes them, with /permissions or sprcode
permissions.`

`ask` rules for `run_command` cover options whose purpose is to run another
command, so that `allow run_command(find)` (which "always" proposes for
`find . -name x`) does not allow `find . -exec sh -c '…' ;`, and the
options of `find` that write a file the rules do not see (`find . -fprintf
.git/config …` would get past the `.git` rule and the workspace boundary;
RFC 0048):

| Command | Patterns |
|---------|----------|
| `find` | `find ** -exec`, `find ** -execdir`, `find ** -ok`, `find ** -okdir`, `find ** -fprint*`, `find ** -fls` |
| `git` | `git ** -c`, `git ** --config-env*`, `git config`, `git ** --upload-pack*`, `git ** --receive-pack*`, `git rebase ** --exec*`, `git rebase ** -x` |
| `rg` | `rg ** --pre*` |
| `tar` | `tar ** --to-command*`, `tar ** --use-compress-program*`, `tar ** -I`, `tar ** --checkpoint-action*` |
| `rsync` | `rsync ** -e`, `rsync ** --rsh*` |
| `ssh` | `ssh ** -o`, `ssh ** -F` |

They are matched like any `ask` rule (wrappers looked through, the command
by its file name), so an `allow` rule cannot pass them and the question
offers no "always"; `--yes` answers them, as any `ask`. The reason reads
`rule ask run_command(find ** -exec, …) (built-in)`. `builtin_except` lifts
one of them when it names the pattern as written: `builtin_except = ["git
config"]`. Joined short options (`tar -xIzstd`) are not caught; commands
that run code by their nature (`make`, interpreters, `awk`, `sed` with
`e`) are not either. The sandbox is the answer to both (see
[Sandbox](config.md#sandbox)).

Secrets in files that are not denied, such as a key in `config.toml`, are
hidden from the model by [`[secrets]`](config.md#secrets) instead.

One built-in `allow` rule comes with the session's scratch directory
(RFC 0029; see `spec/sessions.md`, "Scratch directory"): the `read` and
`edit` groups on `<scratch dir>/**`, shown as `built-in`. It is checked
with the other rules, so the deny rules above, and a `deny` or `ask` rule
of the user that names the path, still win. Without a scratch directory
there is no such rule.

## Extra directories

Each entry of `extra_dirs` is a path or a table:

| Key | Required | Meaning |
|-----|----------|---------|
| `path` | yes | Directory, absolute or starting with `~/`. Resolved like tool paths when the configuration is loaded. |
| `access` | no | `write` (default): all file tools, with the same rules as the workspace. `read`: only `read_file`, `list_files`, `search_files`. **(assumption)** |

A plain string is the same as `{ path = "...", access = "write" }`. A
directory that does not exist is skipped with a warning in the log, so one
configuration can be used on several machines. **(assumption)**

The session's scratch directory is added by `sprcode` as one more
directory with `write` access, also before it exists. It is not listed
among "Other directories" in the prompt, which has a line of its own for
it.

`run_command` always starts in the workspace; `extra_dirs` and `access` do
not limit what a command may touch once it runs, only its redirections.
Limiting commands needs a sandbox (open question 5 in
[`readme.md`](readme.md)).

## Session rules

Pressing `a` ("always") in a TUI permission prompt adds an allow rule to the
session. The prompt proposes the narrowest rule, e.g. `run_command(cargo test
parse)` or `edit_file(src/parse.rs)`, and the user may widen it before
confirming, e.g. to `run_command(cargo test)` or `edit_file(src/**)`. What
each tool proposes is described in [`tools.md`](tools.md), "Permissions".

Session rules are shown with `/permissions` and end with the session; they
are not written to a file. `deny` and `ask` rules from the configuration
still win over session rules.

## Saved rules

An "always" answer can also be saved for later sessions (RFC 0064): for
this workspace, or for every workspace. The answer holds for this session
unless the user chooses otherwise, every time; the TUI and `sprcode chat`
ask for the scope after the rule (see [`tui-questions.md`](tui-questions.md),
"Permission prompts", and [`command-chat.md`](command-chat.md)).

| Scope | Holds for |
|-------|-----------|
| this session | This session, as a session rule (above). |
| this workspace | Every session in this workspace, running ones too. |
| everywhere | Every session of the user. Only for `run_command` and `fetch_url` rules: a path pattern such as `src/**` means something else in each workspace. |

Saved rules are `allow` rules in `permissions.toml` next to the user file
(`$XDG_CONFIG_HOME/sprcode/`, `~/.config/sprcode/`, or the directory of
`--config FILE`), mode `0600`:

```toml
# Written by sprcode; see "sprcode permissions".
version = 1

[[rule]]
allow     = "run_command(cargo test)"
workspace = "/home/user/ws/rust/sprcode"   # left out: every workspace
added     = "2026-12-19"
```

It is not `config.toml`: that file is the user's own writing and has no
scope per workspace. A user who shares the config directory as a dotfile
leaves `permissions.toml` out: it names local paths. Only `sprcode` writes
it; it is seen and changed with `/permissions` (see
[`tui-boxes.md`](tui-boxes.md), "Permissions") and `sprcode permissions`
(see [`command.md`](command.md)). There is no command that adds a rule.

- **Scope.** `workspace` is the session's workspace, resolved, and must be
  equal: a directory below it, another path to it through a link, or
  another worktree of the repository is another workspace.
- **Rules that are not saved.** A rule that matches every call of its tool
  (`run_command`, `run_command(*)`, `run_command(**)`, `fetch_url`, `edit`,
  a first word with a glob), or names a program that runs whatever it is
  given with nothing but options after it, or an option last (`python3`,
  `python3 -c`, `perl -w -e`), is refused with `too wide to save; keep it
  for this session, or write it into the user file`, and the question
  stays open. Such programs are shells (`sh`, `bash`, `zsh`, `dash`,
  `fish`, `ksh`, `mksh`, `ash`, `csh`, `tcsh`, `busybox`, `eval`,
  `source`, `.`), `su`, `ssh`, interpreters (`python`, `perl`, `ruby`,
  `node`, `deno`, `bun`, `php`, `awk`, `gawk`, `mawk`) and `npx`, `bunx`,
  by their name without directories and version (`/usr/bin/python3.12` is
  `python`). Wrappers (`sudo`, `doas`, `env`, `command`, `builtin`,
  `exec`, `nice`, `nohup`, `time`, `timeout`, `xargs`, `watch`, `setsid`,
  `stdbuf`, `ionice`) are looked through with their options, values and
  `NAME=value` words (`env FOO=1 python3`, `sudo -u bob python3 -c`), and
  are too wide alone or with only those. Trailing `*` and `**` count as no
  word. An option of a wrapper is taken to have a value, so `sudo -E apt`
  is refused too; `python3 -m pytest` and `python3 x.py` may be saved. A path rule for `everywhere` is refused the same way. This
  catches a slip of the hand. It is not a boundary: `make` or `cargo test`
  run any code too. `edit(./**)` may be saved for a workspace.
- **Not a session rule.** A saved rule is not added to the session's own
  rules, so removing it later really removes it. The notice says `saved
  for this workspace: allow run_command(cargo test)`. If the file cannot be
  written, the rule holds for the session only and the notice says `not
  saved: REASON; for this session only: allow …`.
- **Reading.** Its directory must be the user's, not writable by others
  (the user's own primary group may write it, as with a umask of `002`);
  one `sprcode` makes has mode `0700`. The file must be a regular file
  (not a link) of the user, not writable by group or others, at most 1 MiB and 1 000 rules, with
  `version = 1` and no unknown key at the top. If anything is wrong with
  it or its directory, **no** saved rule applies, a notice names the error,
  and `sprcode` does not write the file. A rule that does not parse, is refused as
  above, has another key than `allow`, `workspace` and `added` (such as
  `deny`), or has no `allow`, is left out with a notice; `sprcode` keeps
  such an entry as it is when it writes the file. Notices about the file
  come once in a session, and again after the file changed.
- **Writing.** The server and `sprcode run` both write it: under a lock
  (`.permissions.toml.lock` beside it), read again, changed, replaced
  atomically. A rule saved already with the same scope is not added twice.
  `added` is the date in UTC.
- **Taking effect.** Before each tool call a session looks at the file's
  time, size and inode and reads it again when one changed. So a saved or
  removed rule counts from the next call on, in running sessions too.
- **Checking.** Saved rules are one more source in step 4 of the
  [checking order](#checking-order), next to the user's `allow` and the
  session rules: built-in, user, project and agent rules with `deny` or
  `ask` win over them, and the `plan` agent still refuses edits. They hold
  in `sprcode run` too, also with `--no-ask`.
- **Off.** `[permissions] saved = false` neither reads nor offers them; a
  project file may set `false`, not `true`. An answer that asks to save
  then gets `saved rules are off (permissions.saved = false)`.
- **Imports.** An imported session saves nothing: its log may hold an
  answer that saved a rule, but the history records only session rules.

## Project files

A project file may only make permissions stricter, because it comes with the
repository:

- It may set tool keys to `ask` or `deny`, and add rules in
  `[permissions.ask]` and `[permissions.deny]` or detailed `ask` and `deny`
  rules, with `except` and `message`.
- It may not set a tool key to `allow`, have a `[permissions.allow]` table,
  add detailed `allow` rules, set `ask_user` or `todo` to `allow`, set
  `saved` to `true`, or set `extra_dirs` or `builtin_except`. Such a file is rejected with an error
  naming the file and key.
- Its rules are added to the user file's rules; for a tool key, the stricter
  value wins (`deny` over `ask` over `allow`).
- Its `[lsp]` may only have `enabled = false` and `start = "deny"`; any other
  key or value is an error naming it (see [LSP](config.md#lsp)).
- Its `[tui]` may only have `git = false`, which keeps the server from
  running `git` for sessions there (RFC 0050); any other key or value is an
  error naming it.
- It may not have `[mcp]`: an MCP server is a program that runs as the
  user, outside the sandbox (RFC 0057). Such a file is rejected with
  `mcp: only allowed in the user file`.
- Its `[context]` may only have `instructions = false`, which keeps the
  project instructions out of the prompt (RFC 0038); any other key or value
  is an error naming it.

An `except` in a project file only narrows that file's own rule; it cannot
lift a rule of the user file.

Agent files in the workspace follow the same rule: their `allow` rules and
`allow` tool defaults are left out with a warning (see
[`agents.md`](agents.md), "Permissions").

## Who answers

A call that asks opens a question in the session, with everything needed to
decide; any attached client that can answer may answer it: the TUI,
`sprcode chat` in a terminal, or later a web UI (see
[`sessions.md`](sessions.md), "Questions"). A session without such a client
waits.

In `sprcode run` (one-shot) the question is asked on the terminal when standard
input is one. Without a terminal, or with `--no-ask`, `ask` is treated as
`deny`. `--yes` turns `ask` into `allow` for that run; `deny` rules and the
workspace boundary still apply. See [`command.md`](command.md).

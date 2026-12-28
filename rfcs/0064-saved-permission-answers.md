# Saved permission answers

- RFC: 0064
- Status: done
- Milestone: none; `/permissions` was in `todo.md`, "Command list"
- Spec: [`config.md`](../spec/config.md), "Permissions", "Saved rules";
  [`sessions.md`](../spec/sessions.md), "Answers";
  [`protocol.md`](../spec/protocol.md); [`command.md`](../spec/command.md),
  "sprcode permissions"; [`command-chat.md`](../spec/command-chat.md);
  [`tui-questions.md`](../spec/tui-questions.md);
  [`tui-boxes.md`](../spec/tui-boxes.md), "Permissions";
  [`security.md`](../spec/security.md);
  [`readme.md`](../spec/readme.md), open question 3

## Summary

An "always" answer can be kept for later sessions: for this workspace, or
for every workspace. The default stays "this session". Saved rules are
`allow` rules in a file of their own that only `sprcode` writes; `deny` and
`ask` rules still win over them. `/permissions` shows every rule in effect
with its source and removes saved ones, and so does `sprcode permissions`.

## Motivation

- "Always" ends with the session. Each new session asks about `cargo test`
  again. Users who answer the same question many times stop reading it,
  which is worse than a saved rule.
- The way out today is `[permissions.allow]` in the user file. Its rules
  hold in **every** workspace: `cargo test`, allowed for one's own project,
  also runs the build scripts of a repository cloned a minute ago.
- The project file cannot hold them: it comes with the repository and may
  only be stricter.
- `/permissions` is specified and not built, so nobody can see which rules
  apply. Rules that last need a place to see and remove them.

## Scope

In: the scope of an "always" answer, the file, `/permissions`,
`sprcode permissions`, `[permissions] saved`, the security rules.

Out: saving `deny` or `ask` rules; editing the user file from a question;
removing or saving a session rule afterwards; rules that end after some
time; a trust question per repository.

## Design

Everything in this section is a **(proposal)**.

### The answer

`allow_always` gets an optional `save`:

| `save` | Holds for |
|--------|-----------|
| left out | This session, as today. |
| `workspace` | Every session in this workspace, running ones too. |
| `everywhere` | Every session of the user. Only for `run_command` and `fetch_url` rules: a path pattern such as `src/**` means something else in each workspace. |

The rules must allow the call, as today. The server also refuses to save,
and leaves the question open, when a rule

- matches every call of its tool (`run_command`, `run_command(*)`,
  `fetch_url(*)`). `edit(./**)` can be saved for a workspace;
- names only a program that runs whatever it is given, without a further
  word: shells, `sudo`, `doas`, `env`, `xargs`, `ssh`, `python`, `perl`,
  `ruby`, `node` and their like (one list in the code).

The message says `too wide to save; keep it for this session, or write it
into the user file`. This catches a slip of the hand. It is not a boundary:
`make` or `cargo test` run any code too.

A saved rule is not added to the session's own rules, so removing it later
really removes it. The notice says `saved for this workspace: allow
run_command(cargo test)`. If the file cannot be written, the rule holds for
the session only, and the notice says why.

### The file

`permissions.toml` next to the user file: `$XDG_CONFIG_HOME/sprcode/`
(`~/.config/sprcode/`), or the directory of `--config FILE`. Mode `0600`:

```toml
# Written by sprcode; see "sprcode permissions".
version = 1

[[rule]]
allow     = "run_command(cargo test)"
workspace = "/home/user/ws/rust/sprcode"   # left out: every workspace
added     = "2026-12-19"
```

- It is not `config.toml`: that file is the user's own writing and has no
  scope per workspace. It sits next to it so it is easy to find; a user who
  shares the config directory as a dotfile leaves it out (it names local
  paths).
- `workspace` is the resolved path and must be equal. Directories below it
  and other worktrees of the repository do not count.
- **Reading:** a regular file (no link) of the user, not writable by others,
  at most 1 MiB and 1 000 rules. If anything is wrong with it, or the
  version is unknown, **no** saved rule applies, a notice names the error,
  and `sprcode` does not write the file. A rule that does not parse, is
  refused above, or is not an `allow` is left out with a notice.
- **Writing:** read again under a lock, change, replace atomically. The
  server and `sprcode run` both write it.
- **Taking effect:** before each tool call a session looks at the file's
  time and size and reads it again when they changed. So a removed rule is
  gone at the next call, in running sessions too.

### Checking

Saved rules are one more source in step 4 of the checking order, next to
the user's `allow` and the session rules. So built-in, user, project and
agent rules with `deny` or `ask` win over them, and the `plan` agent still
refuses edits. The source reads `saved (workspace)` or
`saved (everywhere)`. They hold in `sprcode run` too, also with `--no-ask`.

`[permissions] saved = false` neither reads nor offers them. A project file
may set `false`, not `true`: it is stricter.

### TUI and chat

After `a`, the prompt has a second line. `Tab` widens the rule as today;
`←` and `→` choose the scope, which starts at "this session" every time:

```
Always allow: run_command(cargo test)                     [Tab] wider
For: ‹this session›  this workspace  everywhere           [←/→] change
[Enter] confirm  [Esc] back
```

With a saved scope chosen, a line says what it means: `later sessions in
~/ws/rust/sprcode will not ask`. Scopes the rule cannot have are left out.
`sprcode chat` asks for the scope after the rule, `1` being the session; its
script form is `sprcode chat NAME always --save workspace RULE`.

### Seeing and removing

`/permissions` opens a box with the rules in effect for the session, in the
order they win: `deny`, `ask`, `allow`, then the tool defaults. Each has its
source: file and line, agent, session, saved with its date, built-in. Typing
filters. `Delete` on a saved rule removes it after a confirmation; others
name the file to change.

```
sprcode permissions [DIR] [--all] [--json]       saved rules for DIR, or all
sprcode permissions remove RULE [--everywhere] [DIR]
```

`--all` marks workspaces that no longer exist. There is no `add`: a model
that follows a README's line could call it. `remove` only makes things
stricter, so a command of a session may call it.

### Protocol

`save` in the answer; requests `permissions` (the rules of a session) and
`remove_saved_rule`; feature `saved_rules`; the next protocol version.
Bridge version 1 is unchanged: a bridge that does not send `save` gets
today's behaviour.

### Security

The checklist of `security.md`:

1. **Input and attacker:** an answer of the user, about a call the model
   chose. The model, or text it read, may aim for a harmless-looking call
   whose rule is useful later. So the session is the default, the narrowest
   rule is proposed first, and the saved scope is spelled out.
2. **What it widens:** every later session in its scope, where no one may be
   watching. Nothing else in `sprcode` widens for longer than a session
   without the user editing a file.
3. **The file itself:** a new built-in `deny` rule for the `edit` group and
   `generate_image` protects it, for a workspace that contains it (the home
   directory). In the sandbox `~/.config/sprcode` is empty. Without the
   sandbox an allowed command can write it, as it can the user file today.
4. **Output to a terminal:** rules are shown with hidden characters visible,
   as in questions.
5. **Limits:** size and number of rules, above.
6. **Project and imported files:** neither can add a saved rule. An imported
   session whose log has a `save` answer saves nothing.

Accepted risks: a rule names a command, not what it does, so after `git
pull` a saved `./deploy.sh` or `cargo test` runs the new code. Another
repository put at the same path gets the rules of the old one.

## Spec changes

- `config.md`: "Saved rules" after "Session rules"; "Checking order";
  "Built-in rules"; "Project files" and the key `saved`.
- `sessions.md`, "Answers": `save`. `protocol.md`: the messages.
- `tui-questions.md`: the scope line. `tui-boxes.md`: the rules box.
  `tui-input.md`: `/permissions` is built.
- `command.md`: `sprcode permissions`. `command-chat.md`: `--save`.
- `security.md`: the entry point and the two accepted risks.
- `readme.md` (spec): open question 3 answered. `readme.md`: "Permissions".

## Implementation plan

1. **The rules box and request**
   - Status: done
   - Files: `src/protocol/`, `src/server/requests.rs`, `src/permissions/`,
     `src/tui/`
   - Result: `/permissions` shows what is in effect. Useful without the rest.
   - Tests: order and sources with user, project, agent, session and
     built-in rules; frame snapshots.
2. **The file**
   - Status: done
   - Files: `src/permissions/saved.rs` (new), `src/permissions/check.rs`,
     `src/config/permissions.rs`
   - Result: saved rules are read and checked; `saved = false`; the built-in
     `deny`.
   - Tests: scope by resolved path, a directory below, a link; each way the
     file can be wrong gives no rules; `deny` and `ask` of every source win;
     a change seen at the next call; a project file with `saved = true`; a
     write into the file from a workspace that contains it.
3. **Saving an answer**
   - Status: done
   - Files: `src/tools/mod.rs`, `src/turn/calls.rs`, `src/tui/prompt.rs`,
     `src/text/dialog.rs`, `src/command/chat/`
   - Result: the scope in the TUI, `sprcode chat` and `sprcode run`.
   - Tests: too wide rules; a path rule for `everywhere`; two writers at
     once; a file that cannot be written; another running session stops
     asking; an import saves nothing; `tests/protocol/v1/` lines.
4. **Removing**
   - Status: done
   - Files: `src/command/permissions.rs` (new), `src/cli.rs`, `src/tui/`
   - Result: `Delete` in the box, `sprcode permissions` and `remove`.
   - Tests: a running session asks again after a removal; JSON output.
5. **Docs and security review**
   - Status: done
   - Files: the spec files above, `readme.md`, `CHANGELOG.md`, `todo.md`
   - Result: the specification says what is built; the change is checked
     with the `security-engineer` skill.
   - Tests: none.

## Alternatives

- **Write into `[permissions.allow]` of the user file.** One place for all
  rules, but they hold everywhere, and a key per workspace would have to be
  added to the file users write by hand.
- **A file in the workspace, ignored by git** (as Claude Code's
  `settings.local.json`). Easy to find, but a repository can ship one, the
  model's tools can write it, and telling a trusted one from a foreign one
  needs state outside the workspace anyway.
- **Only document `[permissions.allow]`.** No code, and keeps the problem of
  the second point in "Motivation".
- **Tie a rule to the contents of the script it names.** Safer for
  `./deploy.sh`, but it says nothing about what `cargo test` or `make` run,
  and asks again after every edit.

## Open questions

Answered before it was built:

1. Both scopes: `workspace` and `everywhere`.
2. The config directory, next to the user file (not the state directory).
3. Too wide rules stop the user: the question stays open.
4. Saved rules hold in `sprcode run --no-ask`.
5. Bridge clients may save rules.

Decided when building: with `--config FILE` the file is in the directory
of FILE; `added` is the date in UTC, as the other dates `sprcode` keeps; a
reading error is shown once per session and again when the file changes;
`Delete`, not `d`, removes in the box, because letters edit its filter;
the box shows the rules of the session's last turn, so an agent changed
since counts from its next turn, as for the calls.

The security review of the build (`spec/security.md`, "Findings", RFC
0064) found four problems, fixed in the same change: `python3 -c`, `env
python3` and `python3.12` could be saved, so wrappers are looked through,
versions ignored, and a program with only options after it is too wide;
the directory of the file must be the user's and not writable by others;
and two older faults of the sandbox: a workspace that held a hidden place
(the home directory) bound it again, readable and writable, and the
directory of a user file outside `~/.config/sprcode` was not hidden.

The original questions:

1. Is `everywhere` wanted at all, or only `workspace` (safer, less to
   build), leaving the rest to the user file?
2. The state directory (proposed), or `~/.config/sprcode/permissions.toml`
   next to the user file, easier to find but shared with dotfiles?
3. Should the list of programs refused for saving stop the user (proposed),
   or only warn?
4. Should saved rules hold in `sprcode run --no-ask` (proposed), or must a
   run without a person name its rules in a file the user wrote?
5. May bridge clients (RFC 0055) save rules (proposed: yes, they run as the
   user), or only `sprcode`'s own clients?

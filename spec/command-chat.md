# sprcode chat

The `sprcode chat` command, split from [`command.md`](command.md), which
holds the other commands, the conventions, the terminal output rules and the
exit codes. The tool lines, notices and question keys are those of
[`sprcode run`](command.md#sprcode-run).

```sh
sprcode chat [NAME]
sprcode chat [--model PROVIDER/MODEL] [--agent NAME] NAME
sprcode chat --new [--name NAME] [--model PROVIDER/MODEL] [--agent NAME] [DIR]
sprcode chat --continue [--model PROVIDER/MODEL] [--agent NAME]
sprcode chat --questions [NAME...]
sprcode chat --list [--json] [NAME...]
sprcode chat NAME CHOICE [--id ID]
```

Talks to sessions in the terminal with lines of text, without the TUI:
a conversation with one session, or only its questions (see
[`sessions.md`](sessions.md), "Questions"). Useful over a plain SSH
connection, in a second terminal, or from a script.

**Conversation** (`sprcode chat [NAME]`): attaches to session `NAME` as an
answering client named `sprcode chat`. Without `NAME`, or with `--new`, it
first creates a session like `sprcode new -d` (workspace `DIR` or the current
directory, `--name`, `--model` or `SPRCODE_MODEL`), then attaches. With
`--continue` (`-c`) it attaches to the last session of the current
directory, as `sprcode --continue` does, or creates one with the same note;
`--continue` with a `NAME`, `--new`, `--name`, `--questions`, `--list` or
`--id` is an error (exit `2`).

```
sprcode: attached to sprcode (~/ws/rust/sprcode, anthropic/sonnet); /help lists commands, Ctrl-D detaches
> fix the failing test in tests/parse.rs
Let me look at the test first.
✓ read_file tests/parse.rs (lines 1–80) — 80 lines
── sprcode · ~/ws/rust/sprcode · q4 ──
run_command: cargo test parse
  in       ~/ws/rust/sprcode, timeout 120 s
  part 1   cargo test parse  ask    default for run_command
[y] allow  [a] always  [n] deny  [e] deny with message  [c] cancel turn
? y
✓ run_command cargo test parse — test result: ok. 12 passed
The test passes now.
>
```

- On attach it shows the session's history first: user messages after
  `> `, model text, tool lines, notices and errors. Then it shows what
  happens as it happens; model text appears as it streams.
- The prompt `> ` shows that the session waits for a message. A line typed
  is sent as a message; while a turn runs it is queued by the session. The
  user's own messages are not shown again; messages from other clients are.
- Tool lines, notices and errors are those of `sprcode run`, on standard
  output, coloured when it is a terminal and `NO_COLOR` is not set.
- A change of the model's task list is one dim line in place of the
  `todo` tool line: `tasks 2/5 done · now: Fix the parser`, `tasks 5/5
  done`, `tasks cleared` (see [`tools-model.md`](tools-model.md), "todo").
- A question of the session (permission or limit) is shown like below, in
  "Questions", with the prompt `? `; the next line answers it, with the
  keys of `sprcode run` and `v` for the pager. An answer the server does not
  accept is shown as `not accepted: …` and asked again. A question answered
  elsewhere closes with `answered in tui pts/3: allow`.
- Commands: `/cancel` cancels the running turn, `/model [PROVIDER/MODEL]`
  shows or changes the model (`--default` also saves it, or with no model the
  current one, as `default_model`, as in the TUI), `/usage` prints the tokens used
  (`tokens: in 45.1k, out 3.2k; context 12.3k`), `/compact [HINT]` shortens
  the conversation (see [`context.md`](context.md), "History size"; the
  lines `sprcode: shortening the conversation` and `sprcode: conversation
  shortened: 161k → 24k tokens`, the latter also in a replay; after an
  attach to a shortened session, once `sprcode: shortened 2× (182 messages
  not sent)`), `/status [NAME]` prints the
  status and statistics of the attached session or of session `NAME` as the
  TUI's status box shows them (see [`tui-status.md`](tui-status.md), "Status box"), as text,
  `/stats [7d|30d|all]` prints the statistics over all sessions of the TUI's
  Global tab as text: Totals, Models, and one line per day with its tokens and
  a bar (see [`tui-status.md`](tui-status.md), "Global tab"),
  `/lsp` lists the language servers of the server (name, root, state, the
  sessions that use them, and for a failed one its last stderr line),
  `/lsp restart NAME` and `/lsp stop NAME` restart or stop one (see
  [`tui-boxes.md`](tui-boxes.md), "Language servers"),
  `/skills` prints the skills found for the session's workspace, one per
  line: `*` before an active one, its name, its directory, and its
  description, `shadowed by …`, `changed on disk; …` or `not found any
  more`, then the warnings; `/skills NAME` turns that skill on or off, and
  the change prints as `sprcode: skills: + NAME` (see [`skills.md`](skills.md)),
  `/agent` (alias `/agents`) prints the agents as `sprcode agents` does,
  `*` before the session's, with `changed on disk; …`, or the session's
  agent first with `not found any more`, then the warnings; `/agent NAME`
  sets that agent, and the change prints as `sprcode: agent: plan (was
  build)` (see [`agents.md`](agents.md), "Switching"); `/agents running`
  prints the running sessions once, as the TUI's Running tab shows them
  (see [`tui-boxes.md`](tui-boxes.md), "Running tab"): name, with `*`
  before the attached one, agent, model, state, what it does now (`asks:
  …` for an open question, `-` when idle), how long its turn has run and
  its tokens,
  `/instructions` shows the project instructions the model got at the last
  turn through the pager, with hidden characters shown visibly, or says
  that no turn has read them yet (see [`context.md`](context.md), "Status
  and the text"),
  `/detach` leaves, `/kill` ends the session and leaves, `/help` lists them.
  A command that changed files (RFC 0065) has a dim line below its tool
  line, with the first 5: `changed src/parse.rs +2 −2, new src/a.rs +9 −0,
  3 more files`.
  A `retry` event prints `sprcode: retrying (1/3): …`; an `instructions`
  event prints its notices (`sprcode: instructions: AGENTS.md (1.1k
  tokens)`).
- Sessions: `/sessions` prints the table of `sprcode ls`, with its git
  column (RFC 0050), the attached session marked `*`. `/attach NAME` attaches to another session and shows its history.
  `/new [NAME] [PROVIDER/MODEL]` creates a session in the attached session's
  workspace, with the note of `sprcode new`, and attaches to it; a word with a `/`
  is the model, and without one it is `default_model`. `/models` lists the
  server's models as `sprcode models` does. The session left keeps running, and a
  question open there stays open for other clients; the line on leaving names
  the session attached last.
- `Ctrl-C` cancels the running turn. With no running turn it prints a hint;
  a second `Ctrl-C` within 1 s detaches.
- `Ctrl-D` (end of input) detaches; the session keeps running and `sprcode
  chat NAME` returns to it. When the session ends, `sprcode chat` ends too.
  Exit `0`; `1` if `NAME` is not a session; `2` for more than one `NAME`.

**Questions** (`sprcode chat --questions [NAME...]`): attaches as an answering client
(named `sprcode chat`) to the named sessions, or to all sessions, including
ones created later. It prints each open question and each new one as it
opens, on standard output, reads the answer as a line on standard input,
and keeps running until `Ctrl-C` or end of input (exit `0`). It does not
show the conversation. The keys are those of `sprcode run`; an answer the
server does not accept is shown as `not accepted: …` and asked again.

```
── sprcode · ~/ws/rust/sprcode · q17 · 12:04 ──────────────────────────────────
run_command: cargo build && ./deploy.sh staging
  in       ~/ws/rust/sprcode, timeout 120 s
  part 1   cargo build          allow  allow run_command(cargo build)  config.toml:28
  part 2   ./deploy.sh staging  ask    default for run_command
  model    "Build passes; deploying to staging now."
[y] allow  [a] always  [n] deny  [e] deny with message  [c] cancel turn
> a
  1  run_command(./deploy.sh staging)
  2  run_command(./deploy.sh)
rule [1]>
  1  this session
  2  this workspace: later sessions in ~/ws/rust/sprcode will not ask
  3  everywhere: later sessions in every workspace will not ask
for [1]>
```

- After the rule comes its scope (RFC 0064; see
  [`config-permissions.md`](config-permissions.md), "Saved rules"), when it may be saved: `Enter` or `1` keeps it for this
  session, `2` saves it for the workspace, `3` for every workspace. Scopes
  the rule cannot have are left out (`everywhere` for a path rule); for a
  rule too wide to save there is no scope question. A wrong number asks
  again. `sprcode run` asks the same way.

- Diffs are shown in full, with colour when standard output is a terminal
  and `NO_COLOR` is not set, highlighted as under "Syntax highlighting"
  below; new file content is shown up to 40 lines,
  then `… N more lines, [v] view all`. `v` shows everything through
  `$PAGER` (default `less`), then asks again.
- With several sessions, questions are shown one at a time, oldest first.
- A question answered elsewhere (TUI, other `sprcode chat`) while shown is
  replaced by `answered in tui pts/3: allow`.
- With no open question, it prints `waiting for questions (Ctrl-C to stop)`
  on standard error.

**Questions from the model** (`ask_user`), in the conversation, with
`--questions` and in `sprcode run`, one question after another:

```
── sprcode · ~/ws/rust/sprcode · q18 ──
  Both work with the current code; the choice decides the migration.
? Question from the model (1/2): Which database should the cache use?
  1) SQLite (recommended) — One file next to the binary, no server.
  2) Postgres — Shared with the API; needs the server running.
Answer: a number, or text of your own; "s" skips, "c" cancels the turn
>
```

- A number chooses an option; with `multiple`, several: `1,3` or `1 3`.
  Text after the numbers and a `:` is added (`1,3: keep the old format`).
- A line that is not numbers is a typed answer. `s` declines, `c` cancels
  the turn. A number out of range, or several without `multiple`, asks
  again.
- After the last of several questions the answers are listed and
  `send [y/n]>` asks; `n` starts again at the first question.

**Syntax highlighting** (RFC 0060): with `tui.syntax_highlight = true` (the
default) and colour on (standard output a terminal, `NO_COLOR` not set),
`sprcode chat` colours code as the TUI does ([`tui-settings.md`](tui-settings.md),
"Syntax highlighting"), with the same grammars, limits and cache:

- **Theme:** always `ansi`, on the terminal's 16 colours: `sprcode chat`
  paints no background, so a syntax theme made for the TUI's background may
  not be readable on the terminal's. Written as SGR sequences; each coloured
  piece ends with a reset.
- **Code blocks of answers**, while they stream and when the history is
  replayed on attach. Text outside a fence is written as it arrives; only a
  line that may still open a fence (up to three spaces, then `` ` `` or
  `~`) waits until it is clear. Inside a fence each line is held back until
  its newline and then written highlighted; the rest is written at the end
  of the message (or of the turn), also when the fence never closes. Fence
  lines are dim. The language comes from the fence; an unknown one stays
  plain.
- **Diffs** in questions: `@@` cyan, the `+` and `-` markers green and red,
  the code after them highlighted, the old and new side of each hunk apart;
  no background tint. The `---`/`+++` header and a file of no known
  language keep whole lines in the diff colours.
- **New files** in questions, by their name; the **command parts** of a
  `run_command` question as shell; **code blocks of the context** of an
  `ask_user` question.
- Text is cleaned of escape sequences and controls first
  ([`command.md`](command.md), RFC 0035), so a grammar never sees, and the
  output never carries, a sequence from the model.
- `--questions` and the questions of `sprcode run` (on standard error, see
  [`command.md`](command.md), "sprcode run") are shown the same way.

**List** (`--list`): prints the open questions, one per line: session, id,
age, summary. `--json` prints the full questions, with all fields of
[`sessions.md`](sessions.md), "Content". Exit `0`, also when there are none.

**Script** (`sprcode chat NAME CHOICE`): answers the open question of
session `NAME` and exits. The form is chosen by the second word: if it is
one of the choices below, this is the script form, otherwise the words are
session names.

| `CHOICE` | Answer |
|----------|--------|
| `allow` | Allow once. |
| `always RULE` | Allow and add `RULE` to the session; must be a rule the server accepts for this call. The words after `always` are joined with spaces. With `--save workspace` or `--save everywhere` the rule is saved for later sessions instead (RFC 0064): `sprcode chat NAME always --save workspace 'run_command(cargo test)'`. |
| `deny [MESSAGE...]` | Deny, with an optional message for the model. |
| `cancel` | Deny and cancel the turn. |
| `continue`, `stop` | Answer a limit question. |
| `decline` | Decline a question from the model. |

| Option | Meaning |
|--------|---------|
| `--new` | Start a new session and chat with it; takes `DIR` instead of `NAME`. |
| `--name` | With `--new`: as for `sprcode new`. |
| `--model` | The model of a new session; with `NAME`, switch the session to it first. This also resumes a saved session whose model is no longer configured. |
| `--agent` | The agent of a new session (default: `agents.default`); with `NAME` or `--continue`, switch the session to it first. With `--model` too, the model is set first and wins over the agent's. |
| `--questions` | Only answer questions, of the named sessions or all, without their conversations. |
| `--list` | List open questions and exit. |
| `--json` | With `--list`: print JSON. |
| `--id ID` | Answer only if `ID` is still the open question; protects a script from answering a newer question it has not seen. |
| `--save SCOPE` | With `always RULE`: save the rule for `workspace` or `everywhere` (RFC 0064). With another choice or form it is an error (`2`). |

Exit codes: `1` if the session has no open question, the id does not match,
the choice does not fit the question, or it was already answered; the
message says which. `2` for a choice that lacks or has extra words, and
for `--id` without `NAME CHOICE`, and for `--save` without `always`.

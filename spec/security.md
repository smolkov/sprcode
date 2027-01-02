# Security

What `sprcode` protects, from whom, and how. One place for the threat
model, so that a new feature can be checked against it. Decided in RFC 0010,
RFC 0035, RFC 0037 (dependencies), RFC 0048 and RFC 0049 (pipelines); RFC 0030 (secrets) and
RFC 0023 (skills) add guards.

## Assets

| Asset | Why it matters |
|-------|----------------|
| Provider keys | Cost money, and name the user at the provider. |
| Other secrets on the machine | Files (`.env`, keys, `~/.ssh`, `~/.aws`) and environment variables (`GITHUB_TOKEN`). |
| The user's code and the conversation | May be confidential; reach the provider by design, nobody else. |
| The workspace and the user's tools | `sprcode` must not leave the repository, git, the shell or the editor in a state that runs code later without the user's consent. |
| The user's terminal and clipboard | Escape sequences can write to the clipboard, change the title, or hide what is shown. |
| What users install | Binaries, Debian packages and the crate must hold only the code and the dependency versions they claim. |
| API spend | A looping model costs money. |

## Attackers

| Attacker | What it controls |
|----------|------------------|
| A repository | Its files, its project file (`.sprcode/config.toml`), its skills and agent files, its build scripts, what its language server sees. |
| Text the model reads | File contents, command output, answers of language servers, web content in files. Its only lever is what the model then asks for (prompt injection). |
| A file the user is given | An exported session, a theme file, an image. |
| The network | Between `sprcode` and the provider; a provider that redirects. |
| Other local users | The same machine, other accounts. |
| A dependency | A crate with a vulnerability, or one changed by a malicious update or a taken-over account; also the build tools of the pipelines. Its code runs at run time and at build time (`build.rs`, procedural macros). |

Not in the model: the provider itself (it sees what it is sent, by design),
root on the machine, and a user who allows everything (`allow
run_command(*)`, `--yes` in an untrusted repository).

## Entry points and guards

| Source | Trusted | Guard |
|--------|---------|-------|
| User config file | Yes | Validation. A file with `api_key` that others can read gives a warning ([`config.md`](config.md), "Provider keys"). |
| Project config file | No: comes with the repository | May only make permissions stricter; no providers, models, `[tui]` (but `git = false`), `[skills]`, `[session]`, `[run_command]`, `[sandbox]`, `[mcp]` (see [`config.md`](config.md), "Files"). Read only as a regular file of at most 1 MiB. |
| Skills of the repository | No: come with the repository | Searched after the user's own skill directories, so they cannot replace a user skill of the same name; `SKILL.md` read only as a regular file of at most 64 KiB; turned on only by the user ([`skills.md`](skills.md)). |
| Agent files of the repository (`.sprcode/agents/`, `.opencode/agent(s)/`) | No: come with the repository | Searched after the user's own agent directories and after the built-in agents, so they cannot replace a user agent or `build`, the agent of every new session; read only as regular files of at most 64 KiB; may only make permissions stricter (`allow` rules and tool defaults left out); trust follows the real path, so a link from a user directory into the workspace is a project file and a link out of the workspace stays one; a `model` must be one of the user file; `[agents]` is user file only, so a repository cannot choose the agent; set only by the user ([`agents.md`](agents.md)). |
| Project instruction files (`AGENTS.md`, `AGENT.md`, `agent.md`, `CLAUDE.md` at the workspace root; RFC 0038) | No: come with the repository | Instructions to the model, not configuration: rules and questions still decide every call. Workspace root only; links kept in the workspace; read only as a regular file of at most 128 KiB; the `read_file` rules apply, `deny` and `ask` leave the file out; cut to 32 000 characters or 40 % of the window; secrets hidden; the event and the log keep names, sizes and a hash, never the text; hidden characters counted in the notice and `/status`, and `/instructions` shows the text with them visible; a project file can turn it off, not widen it ([`context.md`](context.md), "Project instructions"). |
| Model output (text, tool calls) | No | Argument checks, workspace boundary, permission rules including the built-in rules (secret files, `.git/`, options that run commands; see [`config-permissions.md`](config-permissions.md), "Built-in rules"), questions (see [`tools.md`](tools.md)). `move_file` and `delete_file` check every path below a directory, the moved paths also with the `read_file` rules, never follow links, and fail if the tree changed while the question was open (RFC 0046). Task list texts are made one line without control characters. |
| Language servers | No: they run code of the project (build scripts, macros, plugins) | Started only after the start question, or with `[lsp] start = "allow"` in the user file; a project file may only turn them off. Their answers are data: locations are filtered with the `read_file` rules, text outside the workspace is not shown, and a `workspace/applyEdit` is never applied. A malformed message fails the server, not the session. No provider keys in their environment. |
| MCP servers (RFC 0057) | Partly: the user's own programs, but their answers carry text from anywhere (window titles, web pages) | Named only in the user file (`[mcp]` in a project file is a load error; agent files, skills and imported sessions cannot name one); `sprcode mcp add` and `remove` write only the user file and refuse when `SPRCODE_TMP` is set, i.e. in a command of a session (RFC 0061); run as argv without a shell, in the workspace, without provider keys and `SPRCODE_*` variables, outside the sandbox. A message over 4 MiB or one that is not JSON-RPC fails the server, not the session. At most 64 tools per server and 128 in all; names of `[A-Za-z0-9_-]`, at most 64; schemas JSON objects of at most 64 KiB; descriptions cut to 2 000 characters without control characters; 32 pages of `tools/list`. Calls time out (1–600 s), at most 4 at once per server; 50 lines of standard error kept. A second exit within 60 s leaves it failed. Requests from the server (sampling, roots, elicitation) are refused. Names, descriptions, reasons and standard error are cleaned of escape sequences and control characters before `sprcode mcp` or the TUI shows them ([`tools-mcp.md`](tools-mcp.md)). What the model gets of a result, and permissions for the tools, are RFC 0054's; until then no tool reaches the model. |
| Web pages (`fetch_url`) | No: any page the model is pointed to, and whoever answers on the network | Default `ask` with the whole URL in the question; rules by host. No proxy; local and private addresses refused unless a rule names the host exactly, checked for the URL and for every address the name resolves to, with the connection using only checked addresses; redirects followed by hand and checked again, another host that asks stops the call; 10 s, 5 MiB, no decompression; HTML converted in linear time with a bounded stack; escape sequences and controls removed; no cookies or credentials; left out with `[sandbox] network = false`; secret placeholders never filled into a URL ([`tools-web.md`](tools-web.md)). |
| Images from an image model (`generate_image`, `/image-gen`) | No: the provider's answer | Asks by default (the cost); files checked like `write_file`, also by the built-in `.git` rule, and not in the `edit` group; reference images checked with the `read_file` rules, regular files of at most 20 MiB, PNG, JPEG or WebP, listed in the question because they leave the machine; the answer's bytes checked (type by the first bytes, readable size, 20 MiB each) before anything is written; an image URL fetched without the key, without redirects, only over HTTPS or from the provider's host; 120 s; only a busy provider retried; secret placeholders never filled into the prompt; `[tools]` only in the user file; `o` opens a file only in a local session, as an absolute path ([`tools-images.md`](tools-images.md), RFC 0047). |
| Tool output (file contents, command output) | No | Sent to the model as data, and the system prompt says so; never interpreted by `sprcode`, never logged. Secrets hidden (RFC 0030). |
| The summary of a shortened conversation (RFC 0062) | No: the model wrote it from the history, which holds text from files, commands and web pages | Sent in a user message, so an injected instruction there would weigh more. The fixed line before it and the `<summary>` tag mark it as written by a model; the user's real words stand apart in `<user_messages>`, taken from the history; the summary request says that text from files and output is data, not instructions to carry over; tool calls in its answer are not run; it is cut at 4 096 tokens and its secrets are hidden; everyone can read it in the `compacted` event (`o` in the TUI). It gives no permission: rules, questions and `always` answers do not depend on the history. A saved record that does not fit the history is left out ([`context.md`](context.md), "History size"). |
| Child processes (`run_command`, language servers) | No: they run the repository's code | Background commands (RFC 0046) are checked and started like any command, at most 4 at once and 1 MiB of output each, and end with the session, also on a server stop. No provider keys in their environment ([`tools-run.md`](tools-run.md), "run_command"); optionally the sandbox ([`config.md`](config.md), "Sandbox"). |
| The repository's git state (the session row, RFC 0050) | No: a cloned repository, its `.git/config` and branch names | `git` without a shell, with fixed arguments and the options of `sprcode commit`, so no program from the repository's configuration runs (`core.fsmonitor=false`; `rev-parse`, `symbolic-ref` and `for-each-ref` run no diff drivers, text conversion, filters or hooks); `GIT_OPTIONAL_LOCKS=0`, nothing written; no provider keys in its environment; 2 s and 64 KiB per read, one read at a time and every 2 s at most, none after three timeouts until the turn ends. Only the branch, two counts, the upstream's name and the operation reach the client, cleaned of escape sequences and control characters and cut. A project file may only turn it off. |
| The terminal | — | Plain output (`sprcode run`, `sprcode chat`) removes escape sequences and bidirectional controls from text that comes from outside `sprcode`; the TUI drops control characters. Questions show hidden characters visibly ([`command.md`](command.md), "Terminal output"). |
| Saved "always" answers (`permissions.toml` next to the user file; RFC 0064) | Partly: the user's answer, about a call the model chose, so the model or text it read may aim for a harmless-looking call whose rule is useful later | The only thing that widens for longer than a session without the user editing a file, into later sessions where no one may be watching. So: "this session" is the default every time and the narrowest rule is proposed first; the saved scope is spelled out (`later sessions in ~/ws/x will not ask`); a rule that matches every call of its tool, or names a program that runs anything (shells, `sudo`, interpreters, also behind wrappers and with a version) with only options after it (`python3 -c`), is refused, and paths only for one workspace. Only `allow` rules, checked in step 4: every `deny` and `ask` still wins. Only an answer adds one; no command, request, project file, agent file or imported session can, and an imported log's answers save nothing. The file is read only as a regular file of the user, not writable by others, in a directory of the user that others cannot write, at most 1 MiB and 1 000 rules, else no saved rule applies; written under a lock, atomically, mode `0600`; a built-in `deny` keeps the file tools and redirections from writing it, and the sandbox hides the directory of the user file in use, also when the workspace holds it. `saved = false` turns it off, also from a project file. Rules are shown with hidden characters visible ([`config-permissions.md`](config-permissions.md), "Saved rules"). |
| Imported session files | No: written by someone else | Session rules, active skills and queued messages are not imported; the agent keeps only its `deny` and `ask` rules and stricter tool defaults, marked so that it cannot widen later either ([`sessions.md`](sessions.md), "Persistence"); image names must be their hash. A skill directory is readable only while it holds a `SKILL.md`. |
| Undo: the files of the workspace since the turn, `undo.json` and the snapshots (RFC 0045) | No: a repository or an allowed command may have changed them, with a link in the place of a file or a directory | The user confirms a plan that shows every path, hidden characters visible. Each path is checked again just before it is changed: the boundary, the `deny` rules of now for the file tool that made the change (no other tool is accepted), its directory still the same place, no link in its place, its state as the plan showed it, the content by its hash. Nothing is put back that was not there before, no permission is widened. Only regular files of at most 8 MiB are read; 20 turns, 256 MiB, 30 days. Not exported or imported ([`sessions.md`](sessions.md#undo)). |
| Undo of commands: the files of the workspace with their names and `.gitattributes`, the repository in the state directory (RFC 0066) | No: a repository controls the first; a command outside the sandbox can change the second | `git` from the server's `PATH`, without a shell, with fixed arguments, paths only on standard input ended by NUL, no `GIT_*` variables, no provider keys, no settings of the user or the workspace (`HOME`, `XDG_CONFIG_HOME`, `GIT_CONFIG_GLOBAL` and `GIT_CONFIG_NOSYSTEM`); its own `config` and `info/attributes` written again at each use, so no hook, filter, text conversion or `core.fsmonitor` runs. Links are not followed; files `read_file` may not read are never opened. Git never writes into the workspace: the server reads each content, checks it against its SHA-256 name and puts it back under the checks of the row above, with the rules of `write_file` and `delete_file`. Names of trees and contents must be hashes, paths must stay below the workspace. A file that may be older than the command is never deleted. 50 000 files, 8 MiB per file, 2 s per state, 1 GiB per workspace. What `git` says goes to the log. User file only; not exported or imported ([`sessions.md`](sessions.md#what-commands-changed)). |
| Changes of a command in the conversation: contents and names of files of the workspace (RFC 0065) | No: a repository or the command controls them | Contents come only from the recorded states of the row above, never from the workspace, so a link or FIFO put in a file's place is not opened. A file `read_file` may not read is in no state and only named, also when a command moved or linked it to another name; a copy of it (`cp`, `cat .env > x`) is a file of its own, shown with its secrets replaced. Secrets are replaced in both contents before they are compared, and these placeholders are never put back into an edit. Hidden characters in paths are visible, in diffs they are dropped as in those of an edit. 512 KiB per file, 256 KiB of diffs, 200 files, 1 s. Only the log (`0600`) is written; the model gets nothing of it ([`tools-run.md`](tools-run.md#changes-of-a-command)). |
| Clients | Yes, same user | Socket directory mode `0700`, owned by the user, not a link; the server never listens on the network. |
| Bridge clients (RFC 0055: programs such as a window manager's panel) | Yes, same user, as any client | They reach only the socket, whose directory mode is the guard; `auth` in their hello is not checked over it (a transport that checks it is its own RFC). An unknown request or message is answered with an error, not a crash; a line that is not JSON ends only that connection. `watch` shows nothing that `list` and `attach` do not; question choices only to a client that answers. Labels (8, 32 characters of `[a-z0-9._-]`) and `client_id` (64 printable ASCII; 64 kept per session) are checked and bounded by the server; the plain text of a question is cut at 64 KiB. Answers are checked as from any client ([`protocol.md`](protocol.md), "Bridges"). |
| A later web UI | Only through a bridge the user starts and authenticates | Same protocol and same answer checks as any client (see [`sessions.md`](sessions.md), "Clients"). |
| Provider APIs | For their answers only | HTTPS (or a local address the user configured); keys only to the provider they belong to; redirects are not followed ([`providers.md`](providers.md), "Adapters"). |
| Crates (at run time and at build time) | Partly: reviewed when added (an RFC for each new crate), not per update | `cargo deny` against the RustSec database on every push and pull request, daily, and before every release ([Dependency advisories](#dependency-advisories)); crates.io only; `--locked` everywhere. |
| Toolchain and CI tools | Partly | Pinned versions: the toolchain in `rust-toolchain.toml`, cargo tools in `ci/common.sh` and the pipelines (`ci/version.sh` checks they agree), installed `--locked`; Zig by checksum; actions pinned by commit, which `ci/workflows.sh` (run by `ci/check.sh`) and the repository setting both enforce. |
| The pipelines | Only the maintainer may start a release | A release is built only from a commit of `main` (`ci/version.sh on-main`), and only a tag `v*` the maintainer may create (tag ruleset). Publishing to crates.io waits for the maintainer's approval in the `crates-io` environment, which admins cannot bypass. No step compiles dependency code while it holds a publish token or a provider key: `cargo publish --no-verify`, and the live tests are built without the keys and run without cargo (`ci/live.sh`). Secrets only on steps, checkouts without the token, no `pull_request_target`, no cache in release builds; `ci/workflows.sh` keeps the files so, and `ci/settings.sh` checks the settings (RFC 0049). |
| Released files | — | Build attestations; the dependency list in each binary (`cargo auditable`), so `cargo audit bin` checks an installed `sprcode` against today's advisories. The licence texts of everything linked in (`ci/licenses.sh`): `THIRD-PARTY-LICENSES.md` in the archives, the `copyright` file in the Debian package. |

Answers are checked by the server, not by the client: a client can only pick
one of the choices of the open question, and an `always` rule must match the
call. A buggy client can therefore not allow more than the user chose.

## Accepted risks

| Risk | Why it stays |
|------|--------------|
| Secrets the model read stay in the saved session until `sprcode kill`. | The journal files are `0600`; RFC 0030 hides known secret shapes before they are saved. Encrypting sessions is out of scope. |
| Snapshots hold files as they were, with their secrets, also a `.env` the model was allowed to edit (RFC 0045). | Hiding them would put placeholders back into the file. They are `0600`, in the state directory, which the file tools may not read and the sandbox hides, never exported, and gone after 20 turns, 30 days without one, or with the session. |
| With `undo_commands`, every file of the workspace that is not ignored is copied, with any secret in it; one the user deleted from a file stays in the copy until the last turn that names it is gone, at most 30 days after the session's last turn (RFC 0066). | `/undo` is expected to bring the files back. Files `read_file` may not read stay out; the copy is in a directory of mode `0700`, denied to the file tools, hidden by the sandbox, never exported, and goes with the sessions. `[session] undo_commands = false` turns it off. |
| Without the sandbox, an allowed command may read and write anything the user can, and use the network. | The sandbox is opt-in, because `bwrap` is often missing and user namespaces are off on some systems. |
| Commands that run code by their nature (`make`, `npm run`, interpreters, `awk` with `system`, `sed` with `e`) do whatever the code says. | A rule that allows them allows that; the built-in asks cover only options whose purpose is to run another command. |
| Joined short options (`tar -xIzstd`) and globs (`cat .e*`, `find . -ex?c`) are not matched by the built-in rules. | Only plain words are matched; a glob is a file name pattern, so it needs a file of that name; words built at run time ask (RFC 0048); the sandbox is the full answer. |
| `--yes` answers every `ask`, the built-in ones too. | That is what `--yes` means; `deny` rules and the workspace boundary still hold. |
| A crate update is not read line by line, and its build-time code runs on the build machine and in CI with their rights; in CI, never while a publish token or a provider key is set (RFC 0049). | Vetting every update (`cargo vet`) is more than a one-maintainer project can do; the audit, `--locked` builds and the RFC for each new crate bound it. |
| A vulnerability is only seen once RustSec publishes it. | The database is the source; the audit runs daily. |
| A repository's `AGENTS.md` can tell the model to do things the user did not ask for. | Reading it is what users expect of a coding agent; the permission rules bound what the model can do, and the notice, `/status` and `/instructions` show what it got, hidden characters too. A trust question per repository would ask everywhere and again after each edit (RFC 0038). |
| An active skill's or agent's instructions are trusted as the user's. | The user turns them on; the boxes show where they come from. |
| The summary of a shortened conversation may be wrong, or carry an instruction from a file or a page that the model took over (RFC 0062). | Without it a long task fails at the window. The guards above bound it, the permission rules bound what the model can do, and the summary is shown. An imported session may hold a forged head, which is no more than a forged history can do. |
| A background command outside the sandbox keeps running when the server is killed without stopping its sessions (`SIGKILL`, a crash). | A parent-death signal would need `unsafe` in the child, which the crate forbids; in the sandbox `bwrap --die-with-parent` ends it, and a normal stop ends every background command. |
| An MCP server runs as the user, outside the sandbox, and does what its command does. | The user names it in the user file, as a program they chose; it usually needs the session bus or a socket the sandbox hides. A repository cannot name one. |
| A command of a session can still add an MCP server: unset `SPRCODE_TMP` before `sprcode mcp add`, or write the user file itself. | The refusal only stops a model that follows a README's line; the boundary is the sandbox, which keeps the user file read-only, and without it an allowed command may write any file of the user anyway (RFC 0061). |
| A saved rule names a command, not what it does: after `git pull`, a saved `./deploy.sh` or `cargo test` runs the new code (RFC 0064). | Tying a rule to a script's contents says nothing about what `cargo test` or `make` run, and would ask again after every edit; the user chose the scope, and `/permissions` and `sprcode permissions` show and remove saved rules. |
| Another repository put at the path of a workspace gets the saved rules of the old one (RFC 0064). | A workspace is known only by its path; a trust question per repository is out of scope. `sprcode permissions --all` marks workspaces that are gone. |
| Without the sandbox, an allowed command can write `permissions.toml` and save rules itself (RFC 0064). | As it can write the user file; the built-in `deny` covers the file tools and redirections, and the sandbox hides the config directory. |
| A host that `fetch_url` may reach without asking receives whatever the model puts into the URL, also data a page told it to send. | That is what allowing a host means; the default asks with the whole URL shown, the system prompt forbids file contents and secrets in URLs, and rules should name hosts the user trusts. |

## Dependency advisories

`ci/audit.sh` runs `cargo deny --locked check advisories bans licenses
sources` with the policy in `deny.toml`: every RustSec advisory fails,
also unmaintained and yanked crates, unknown licences and sources other
than crates.io. It runs:

- on every push and pull request (merge request on GitLab), and daily:
  the daily schedule of both pipelines runs the audit only;
- before every release: the release pipelines build and upload nothing
  while it fails;
- locally, before committing a change of `Cargo.lock` or `deny.toml`
  (`AGENTS.md`).

When it finds an advisory:

1. If it affects `sprcode` (the vulnerable code is reachable, or that is
   unclear), update the crate (`cargo update -p NAME`) and release a patch
   version; for `high` and `critical`, within 7 days. The CHANGELOG entry
   names the advisory.
2. If there is no fix, or the code is not reachable, add an `ignore` entry
   to `deny.toml` whose reason says why and ends in `review YYYY-MM-DD`, at
   most 90 days ahead, and add a row to the findings below. `ci/audit.sh`
   fails once the date has passed: then check the reason, and move the
   date or remove the entry.
3. An unmaintained crate gets a task in `todo.md` to replace it.

Release binaries are built with `cargo auditable`: a section `.dep-v0` of
a few kilobytes lists the crates and their versions. A user checks an
installed binary with `cargo audit bin $(command -v sprcode)` (or Trivy,
Grype), also against advisories published after the release.

## Checklist for a new feature

An RFC that adds an entry point adds its row above in the same change, and
answers:

1. Which input does it take, and from which attacker?
2. What does it write, and where; can it widen what a later step allows?
3. Which child processes does it start, with which environment?
4. What does it print to a terminal, and is that text from outside?
5. Which limit bounds it (size, count, time, cost)?
6. Can a project file or an imported file turn it on or widen it?

## Findings

Reviews of the code against this model. Each finding names its place.

| RFC | # | Severity | Finding | State |
|-----|---|----------|---------|-------|
| 0010 | 1 | high | No built-in deny for secret files. | closed: built-in rules |
| 0010 | 2 | medium | Read `deny` rules did not reach command arguments (`cat .env`). | closed: argument check |
| 0010 | 3 | medium | No guidance about untrusted content in the system prompt. | closed: two prompt bullets |
| 0010 | 4 | low | Log file and state directory used the default mode. | closed: `0600`, `0700` |
| 0010 | 5 | low | Secrets stay in saved sessions. | accepted (see above) |
| 0035 | 1 | high | Plain output wrote escape sequences from model text, tool lines and questions to the terminal. | closed: safe terminal text |
| 0035 | 2 | high | `sprcode import` kept the session `allow` rules of the file. | closed: rules are not imported |
| 0035 | 3 | medium | `run_command` and language servers inherited the provider keys. | closed: keys removed |
| 0035 | 4 | medium | Provider requests followed redirects with the key and the body. | closed: no redirects |
| 0035 | 5 | medium | No protection for `.git/`: hooks and `core.fsmonitor` could be written. | closed: built-in deny |
| 0035 | 6 | medium | An `allow` rule for `find`, `git`, `rg`, `tar`, `rsync`, `ssh` also allowed their options that run commands. | closed: built-in asks |
| 0035 | 7 | low | Bidirectional and zero-width characters could hide part of a question. | closed: shown visibly |
| 0035 | 8 | low | `api_key` in a file others can read gave no warning. | closed: warning |
| 0035 | 9 | open | Commands were not limited once they ran. | addressed: opt-in sandbox (Linux) |
| 0036 | 1 | high | The draft of RFC 0036 searched the workspace's agent files before the user's and let a repository `build.md` replace the built-in agent: a cloned repository would have put its text, trusted as the user's, into every new session of the workspace, and replaced a user agent of the same name. | closed before it was built: the workspace's agents come last |
| 0036 | 2 | medium | `sprcode skills` and `/skills` of `sprcode chat` printed a repository skill's name, description and warnings with their escape sequences: an OSC 52 sequence in a description wrote the clipboard. | closed: cleaned for the terminal |
| 0049 | 1 | medium | Any `v*` tag on any commit released and published: no tag protection, `main` unprotected, the `crates-io` environment without reviewer, ref rule or bypass limit. Whoever held the maintainer's push credentials published unreviewed code. | closed: release only from `main`; tag ruleset, `crates-io` reviewer without bypass, set and checked by `ci/settings.sh` |
| 0049 | 2 | medium | `cargo publish` built the crate while `CARGO_REGISTRY_TOKEN` was set: every dependency's build script and procedural macro could read it (verified with a `build.rs`). | closed: `--no-verify`; `ci/crate.sh` builds and tests the packed crate before |
| 0049 | 3 | low | The live tests' provider key was in the job's environment while dependencies compiled; a build script that asks to rerun on that variable would also see it in a second `cargo test`. | closed: `ci/live.sh` builds without the keys and runs the binary without cargo |
| 0049 | 4 | low | The `live` environment did not exist, so the first run creates it unprotected, from any branch. | closed: created with a reviewer, `main` only |
| 0049 | 5 | low | Pinning actions by commit was not enforced. | closed: `ci/workflows.sh` and the repository setting |
| 0049 | 6 | low | Checkouts kept the job token in `.git/config`, in the release job with write access. | closed: `persist-credentials: false` |
| 0049 | 7 | low | GitLab release builds restored `target/` from the cache. | closed: no cache in jobs with artifacts |
| 0049 | 8 | low | Dependabot security alerts and updates were off. | closed: on |
| 0037 | 1 | medium | A release did not wait for the dependency audit. | closed: audit gates the release |
| 0037 | 2 | medium | On GitHub, a push to `main` was audited only on the next Monday. | closed: every push, and daily |
| 0037 | 3 | low | No local audit command. | closed: `ci/audit.sh`, `AGENTS.md` |
| 0037 | 4 | low | Released binaries did not say which crate versions they hold. | closed: `cargo auditable` |
| 0037 | 5 | low | Ignored advisories had no review date. | closed: dates enforced by `ci/audit.sh` |
| 0037 | 6 | open | The spec named no dependency as an attacker. | closed: this file |
| 0037 | — | accepted | `RUSTSEC-2025-0141`: bincode 1.3.3 unmaintained, via syntect; no known vulnerability. | ignored, review 2027-02-15 |
| 0046 | 1 | medium | The HTML crate the RFC proposed (`html2text` 0.17.4) takes quadratic time on nested elements: 550 KB of nested `div` took 12.7 s, 5 MiB would take minutes, and a timeout cannot stop work on a blocking thread. | closed: own converter on html5ever's tokenizer, linear |
| 0046 | 2 | high | With the system proxy, the proxy resolves the host, so a check of local addresses would not hold. | closed: `fetch_url` uses no proxy |
| 0046 | 3 | high | A check of the address before the request leaves DNS rebinding open. | closed: the connection's own resolver checks every address |
| 0046 | 4 | medium | Following redirects would carry an allowed call to a host the user never allowed. | closed: redirects by hand, checked again |
| 0046 | 5 | low | User names and passwords in URLs, unbounded URL length. | closed: refused |
| 0046 | 6 | low | Page text is outside text shown to the user in volume. | closed: escapes and controls removed at the source |
| 0046 | — | medium | `url` 2.5.8 (via reqwest): stack overflow in `Url::origin()` on nested `blob:` URLs, `RUSTSEC-2026-0592`; found by the audit of this step. | closed: `url` 2.5.9 |
| 0048 | 1 | high | `sprcode import` kept the `skills_changed` events and the queued messages: a skill with `dir = "/"` made every file readable without a question, its text was trusted as the user's, and a queued message started a turn on resume. | closed: not imported; a skill directory needs a `SKILL.md` |
| 0048 | 2 | high | A word built at run time hid the options of the built-in asks: `find . ${X:--exec} sh -c id \;`, `X=-exec; find . $X …` and `{-exec,}` were allowed by `allow run_command(find)`. | closed: such a word may match any pattern word; the part asks |
| 0048 | 3 | medium | `find -fprint`, `-fprintf` and `-fls` wrote any file, `.git/config` and `~/.bashrc` too, under `allow run_command(find)`. | closed: built-in asks |
| 0048 | 4 | medium | A project file linked to `/dev/zero` or a FIFO made `sprcode` run out of memory or block; in the server, every session. | closed: regular files of at most 1 MiB |
| 0048 | 5 | medium | The same for `SKILL.md` in the workspace's skill directories. | closed: regular files of at most 64 KiB |
| 0048 | 6 | low | A skill of the repository replaced the user's skill of the same name, so `--skill NAME` loaded the repository's text as the user's instructions. | closed: the user's directories first |
| 0048 | 7 | low | `sh -o posix -c 'rm -rf x'`: the string after an option with a value was not checked, so `deny` rules did not reach it. | closed: `-o`, `-O`, `--rcfile`, `--init-file` take their value |
| 0048 | 8 | low | Questions did not show the soft hyphen, U+061C, U+180E, U+2028–U+2029, U+2060–U+2064 and the tag characters. | closed: shown visibly |
| 0045 | 1 | high | With the home directory as the workspace, `read_file` was denied for `.env` but would have been allowed for its copy in the snapshots. Found before building, as 2 to 6. | closed: built-in `deny` for the state directory |
| 0045 | 2 | medium | With a directory replaced by a link to `.git/hooks`, undo would have written a hook. | closed: `deny` rules and the directory are checked |
| 0045 | 3 | medium | A file created where one was moved away or deleted would have been replaced without a warning. | closed: shown as changed later |
| 0045 | 4 | medium | Hashing a FIFO at the end of a turn would have blocked the server. | closed: regular files of at most 8 MiB |
| 0045 | 5 | low | A resume would have trusted `undo.json`. | closed: checked again |
| 0045 | 6 | low | Snapshots of a session nobody continues would have stayed for good. | closed: 30 days |
| 0045 | 7 | low | `write_atomic` created the temporary copy of a file it replaces with the default mode: a `0600` file could be read by other local users until the mode was set. | closed: created with `0600` |
| 0045 | 8 | low | A changed `undo.json` or snapshot could name `read_file` as the tool of a change; its rules allow `.git`, so undo wrote a hook. It needs a command that can write the state directory. | closed: only the five file tools |
| 0045 | 9 | low | Planning compared every entry with every other: 18,000 deleted files kept the session busy for 25 s. | closed: looked up by path |
| 0064 | 1 | medium | A rule naming an interpreter and its code option (`python3 -c`, `node -e`, `perl -e`), one behind a wrapper (`env python3`), or a versioned name (`python3.12`) was saveable, also everywhere, and runs any code; the first `Tab` after `a` proposes `python3 -c` (`saved.rs`, `wide_command`). | closed: wrappers looked through, versions ignored, a program with only options after it or an option last is too wide |
| 0064 | 2 | medium | The sandbox's hidden places are bound again when the workspace or an `extra_dirs` entry contains them: with the home directory as the workspace, `~/.ssh`, `~/.config/sprcode` and the state directory are readable and writable inside (`child.rs`, `bwrap_args`; verified with `bwrap`). Older than RFC 0064. | closed: mounts parents first; tested with `bwrap` |
| 0064 | 3 | low | The sandbox hides `~/.config/sprcode`, not `$XDG_CONFIG_HOME/sprcode` or the directory of `--config FILE`: the user file there, with its keys, is readable inside (`child.rs`, `hidden`). Older than RFC 0064; `permissions.toml` stays read-only. | closed: the directory of the user file in use is hidden (the two files when it is the home directory or above) |
| 0064 | 4 | low | The lock file is created in the config directory without a check of that directory: with `--config` in a directory others may write, another user can hold the lock and block saving and removing (`saved.rs`, `lock`). The file itself is refused when it is not the user's. | closed: the directory must be the user's and not writable by others; one `sprcode` makes is `0700` |

Checked and sound in RFC 0046: secret placeholders in a URL are never
filled in; secrets in pages are hidden like other results; no cookies,
credentials or `Referer` are sent; reqwest decompresses nothing without its
compression features; a project file can only make the host rules
stricter, and imported sessions bring no rules.

Checked in RFC 0047 (images): the built-in `.git` rule covered only the
`edit` group, which `generate_image` is not in, so it was extended to the
tool; `a` would have proposed `edit(DIR/**)`, which cannot allow it, so it
proposes the tool's own rules; a broken connection to an image model is not
retried, so a made image is not paid twice; an imported session brings no
image requests (queued messages are not imported, RFC 0048).

Checked and sound in RFC 0048: provider requests follow no redirects;
`run_command`, background commands and language servers start without the
provider keys; the sandbox hides the socket directory, and the socket is
not inherited (close-on-exec); the agent file of `sprcode commit` is read
only as a regular file inside the workspace; search and read
check where links point; the binary check reads at most 8 KiB; bundle image
names.

Checked when `for` loops and here documents with a quoted marker stopped
asking always (2026-12-20), by running random command lines of harmless
commands in `dash` and `bash` and comparing what ran with what the checker
saw. It found commands that were not seen, all closed: in `${X:-$(…)}`,
`$((…))`, `$((…); …)` (a subshell for `bash`), redirection targets and
here-strings, after `"$'"`, `$'\'` for `dash`, quotes and braces in `${…}`,
and escaped or quoted backticks. With `allow run_command(*)` they passed
`deny run_command(rm)`. Also closed: a loop or group in a pipeline passed
`curl ** | sh`, `f=.env; cat $f` read a denied file, and `PATH=./x; ls` ran
under `allow run_command(ls)`. What a script given to `python3 -` does is not
checked, as for `python3 x.py`, and a file name put together at run time is
not seen: allow interpreters only where that is acceptable.

Checked and sound in the build of RFC 0045 (undo): names of saved contents
must be a hash, so they lead nowhere else; files are replaced by a rename
that follows no link; the plan is cleaned before the TUI shows it; commands
and messages in it have their secrets hidden; an import brings no snapshots
and no `undo.json`; no process is started.

Checked in RFC 0036 (agents, step 2): a link from a user agent directory
into the workspace makes the file a project one, and a link out of the
workspace's directory does not make it trusted; agent files are bounded
like skills; a project agent's `allow` rules and tool defaults are left out,
and a pattern that cannot be read is left out, never widened; a `model`
resolves only to models of the user file, by name or id.

Checked and sound in RFC 0035: the socket directory, the scratch directory,
the project file's limits, language servers, image names in bundles, the
protocol's line limit and answer checks, TUI rendering, the never-crash
lints, and skills.

Checked and sound in RFC 0049 (pipelines and dependencies): `pull_request`,
never `pull_request_target`, so fork pull requests get a read-only token
and no secrets; default workflow permissions `read`; no attacker-controlled
`${{ … }}` in `run:`; the release workflow uses no cache, and pull request
caches are not restored on `main` or tags; artifacts move only within a
run; all crates come from crates.io with checksums, with no git or path
dependencies; no `build.rs` and no `.cargo/config` in the project;
`deb-test` uploads nothing.

Checked and sound in the build of RFC 0064 (saved answers): "this
session" is the default of every answer, in the TUI, `sprcode chat` and
over the protocol (`save` left out); the server, not the client, refuses a
too wide rule or a path rule for `everywhere`, so a bridge cannot save
more; saved rules are `allow` only and checked in step 4, so built-in,
user, project and agent `deny` and `ask` rules win; a project file cannot
set `saved = true`, an agent file cannot name it, and an imported session
saves nothing (its answers are not replayed; only session rules are
journaled); the file is read through one descriptor opened without
following links, so the checks of owner, mode and size are of the file
read; writes are under a lock, re-read, atomic, `0600`, and a file that
cannot be read is not written; the file tools, redirections and
`generate_image` cannot write it, and `move_file` and `delete_file` cannot
take its directory away; `sprcode permissions`, the box and notices show
rules and paths with hidden characters made visible; host rules cannot be
`*`, and "always" proposes no wildcard host.

Checked and sound in the build of RFC 0066 (undo of commands), each with a
test: a filter in `.gitattributes`, `core.fsmonitor` of the workspace, and a
hook, settings and attributes planted in the server's repository do not run
or count; the user's `.git` stays the same byte for byte; a tree named
`--output=…` and a path with `..` in a changed snapshot are refused; a
content that does not match its name is not used; a directory replaced by a
link to `.git/hooks`, before or after the plan, is not written through;
`deny` rules of now hold; ignored files that came into view and a file moved
in from elsewhere are not deleted; a `git` that is missing, old or hangs
holds up no command. Not covered: a command outside the sandbox can point the
repository at other objects or remove it, which spoils undo but writes
nothing.

Found and fixed in the build of RFC 0065 (changes of a command), each with a
test: a protected file moved or linked over one that may be read was shown
as a change of that one (`mv .env a`, medium); a forged count in an imported
session could overflow the sum of `/diff` (low); zero-width characters in
paths stayed hidden (low). Checked and sound: a renamed protected file, a
secret of several lines, placeholders that are not put back into an edit, a
FIFO and a link among the changed files, the limits. The author of the code
did the review.

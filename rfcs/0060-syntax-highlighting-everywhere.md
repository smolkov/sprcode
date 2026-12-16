# Syntax highlighting: more grammars, `sprcode chat` and `sprcode run`

- RFC: 0060
- Status: done
- Milestone: "Syntax highlighting (RFC 0017)" in [`todo.md`](../todo.md)
- Spec: `spec/tui-settings.md` "Syntax highlighting"; `spec/command-chat.md`;
  `spec/command.md` "sprcode run"; `spec/config.md` "TUI"

## Summary

Two open tasks of RFC 0017. First, the grammars of `two-face` (the set `bat`
ships) replace `syntect`'s own, so TOML, TypeScript, TSX, Dockerfile,
Terraform and others are highlighted. Second, `sprcode chat` and the
questions of `sprcode run` highlight code blocks, diffs, new files and
commands like the TUI does, as ANSI escape sequences. The highlighter moves
out of `src/tui/` so the TUI and the text clients share it.

## Motivation

- `Cargo.toml`, `config.toml` and every `.ts` file of a diff are plain or
  coloured as JavaScript; these are among the files the agent edits most.
- `sprcode chat` shows answers and permission questions with only `+`/`-`
  line colours; a long diff or code block is hard to read there, and it is
  the client used over SSH and in plain terminals.

## Scope

In:

- `two-face` grammars for every place the TUI highlights.
- `sprcode chat`: code blocks of answers (also when the history is replayed
  on attach), diffs, new files and the command of permission questions,
  code blocks of `ask_user` questions.
- `sprcode run`: the same in its questions on standard error.

Out:

- Tool output, the final answer of `sprcode run` on standard output (stays
  plain Markdown for pipes and files), `--report`, `sprcode export`.
- More syntax themes from `two-face` (open question).
- The last open task, looking at the colours of each bundled theme in a real
  terminal, stays a manual task.

## Design

### Shared highlighter

`src/tui/highlight.rs` is split **(proposal)**:

- `src/highlight/` (new): grammar loading, `by_token`, `by_path`, `shell`,
  the syntax themes (`ansi`, `sprcode`'s own palettes, `syntect`'s), the
  cache, the limits (5000 lines, 2000 characters) and incremental
  highlighting. It returns lines of `(text, syntect Style)` and knows nothing
  of `ratatui`.
- `src/tui/highlight.rs`: maps those styles to `ratatui` styles with the
  TUI's `Colouring`, as now.
- `src/text/highlight.rs` (new): maps them to SGR sequences (`38;5;N`,
  `38;2;R;G;B`, the 16 colours, bold, italic) and resets at each line end.

`Colouring` moves with it, so both clients find true colour from
`COLORTERM` the same way.

### Grammars

`two-face`'s `syntax::extra_newlines()` replaces `syntect`'s
`default-syntaxes`. The aliases in `by_token` stay; `ts`, `typescript` and
`tsx` point to TypeScript instead of JavaScript. Loading stays in the
background thread.

`sprcode` uses `fancy-regex`, not Oniguruma. A grammar whose patterns
`fancy-regex` cannot compile fails when it is first used: such grammars are
left out of the set at load time **(proposal)**, and a test lists the
languages that must load (Rust, TOML, TypeScript, TSX, Python, Go, Shell,
YAML, JSON, Markdown, Dockerfile, Makefile).

### `sprcode chat`

- **Setting:** `tui.syntax_highlight` applies; `false` keeps today's
  output. It needs colour on (`Terminal::colour`: standard output is a
  terminal and `NO_COLOR` is not set).
- **Theme:** always `ansi` **(proposal)**. `sprcode chat` does not paint a
  background, so only the terminal's own 16 colours are sure to be readable
  on it; a syntax theme made for the TUI's background is not.
- **Code blocks while streaming:** the text outside a fence is written as it
  arrives, as now. Inside a fence, a line is held back until its newline
  and then written highlighted; the rest is flushed at the end of the
  message, also when the fence never closes. The fence lines stay dim. The
  language comes from the fence, as in the TUI.
- **Diffs in questions:** as the TUI: `@@` cyan, the `+` and `-` markers in
  green and red, the code after them highlighted, old and new side apart.
  No background tint. A file of no known language keeps whole-line colours.
- **Commands:** the command of a `run_command` question highlighted as
  shell.
- **Cleaning first:** text is cleaned of escape sequences and controls
  (`spec/command.md`, RFC 0035) before it is highlighted, so a grammar never
  sees, and the output never carries, a sequence from the model.

### `sprcode run`

Its questions use the same rendering as `sprcode chat` when standard error
is a terminal and `NO_COLOR` is not set **(proposal)**. Tool lines and
notices stay without colour; standard output does not change.

## Dependencies

- `two-face` 0.5 (`MIT OR Apache-2.0`), with `default-features = false`
  and `syntect-fancy`. It embeds `bat`'s compiled grammar set. The licences
  of the grammars inside it are checked in step 1 and listed where the
  project lists third-party notices; the binary size and the load time
  before and after are written into the RFC.
- `syntect` drops the `default-syntaxes` feature.

## Spec changes

- `spec/tui-settings.md`, "Syntax highlighting": the languages are those of
  `two-face`; a `ts` fence is TypeScript; the table names `sprcode chat` and
  `sprcode run`.
- `spec/command-chat.md`: code blocks, diffs, new files and commands
  highlighted; the line held back in a fence; the `ansi` theme.
- `spec/command.md`, "sprcode run": questions coloured on a terminal; the
  **(assumption)** "no colour" kept for tool lines and standard output.
- `spec/config.md`, "TUI": `syntax_highlight` also covers `sprcode chat`
  and `sprcode run`.

## Implementation plan

1. **Shared highlighter**
   - Status: done
   - Files: `src/highlight/` (new), `src/tui/highlight.rs`,
     `src/tui/style.rs`, `src/lib.rs`
   - Result: the same TUI output, from the moved code.
   - Tests: the existing highlight and TUI tests pass unchanged; the new
     module's tests cover the cache and limits without `ratatui`.
2. **`two-face` grammars**
   - Status: done
   - Files: `Cargo.toml`, `Cargo.lock`, `src/highlight/`,
     `spec/tui-settings.md`, `deny.toml` if needed
   - Result: TOML, TypeScript, TSX and the others highlighted in the TUI.
   - Tests: the list of languages that must load; `by_token("ts")` and
     `by_path("Cargo.toml")` find their grammar; a TOML and a TSX snippet get
     more than one style. `ci/audit.sh` passes.
3. **ANSI output**
   - Status: done
   - Files: `src/text/highlight.rs` (new), `src/text/mod.rs`
   - Result: highlighted lines as SGR text for the 16, 256 and true colours.
   - Tests: exact escape sequences for a short Rust snippet in each mode;
     every line ends with a reset; cleaned input stays cleaned.
4. **Questions in `sprcode chat` and `sprcode run`**
   - Status: done
   - Files: `src/text/question.rs`, `src/command/run.rs`,
     `src/command/chat/questions.rs`, `spec/command-chat.md`,
     `spec/command.md`, `spec/config.md`
   - Result: diffs, new files and commands highlighted in questions.
   - Tests: rendered questions with colour on, off, `NO_COLOR` and
     `syntax_highlight = false`; a diff with a comment opened on a `-` line
     does not colour the `+` lines.
5. **Answers in `sprcode chat`**
   - Status: done
   - Files: `src/text/conversation.rs`, `src/command/chat/talk.rs`,
     `spec/command-chat.md`, `readme.md`, `todo.md`
   - Result: code blocks highlighted while streaming and on replay.
   - Tests: a message streamed in pieces that split a fence, a line and a
     multi-byte character gives the same output as the whole message; an
     unclosed fence is flushed at the end; text outside fences is written
     without delay.

## Alternatives

- **`tree-sitter`:** better grammars, but a C compiler in the build and one
  crate per language; RFC 0017 chose `syntect`.
- **Own `.sublime-syntax` files for TOML and TypeScript only:** smaller, but
  every further language is work for this project.
- **Oniguruma (`regex-onig`):** compiles every `bat` grammar, but needs a C
  library; `fancy-regex` keeps the build pure Rust.
- **Following `tui.theme` in `sprcode chat`:** the TUI's colours, but
  unreadable where the theme's background is not the terminal's.

## Decisions

Accepted by the user on 2026-12-16 with the proposals:

1. **Missing grammars:** left out. `two-face`'s `fancy` set already leaves
   out the grammars `fancy-regex` cannot compile (ARM assembly, JavaScript
   (Babel), LiveScript, PowerShell, Sass, Salt State); no filter of our own
   is needed. No Oniguruma.
2. **Theme in `sprcode chat`:** always `ansi`.
3. **`sprcode run` questions:** coloured when standard error is a terminal
   and `NO_COLOR` is not set.
4. **Syntax themes of `two-face`:** not offered.

## Results

- **Grammars:** 75 → 221 (`two-face` 0.5.3, bat 0.27.0). The 12 languages
  of the test load and parse; TOML, TypeScript, TSX, Dockerfile and
  Terraform are found by file name.
- **Binary size** (release, Linux x86_64): 20,052,736 → 20,680,456 bytes
  (+613 KiB).
- **Load time** of grammars and themes (release): 1.7 ms → 2.5–4 ms.
- **First use of a grammar** compiles its patterns: Rust 27 ms, TOML 4 ms,
  TypeScript about 210 ms (release). The TUI and `sprcode chat` highlight
  on their own thread, so the first TypeScript block waits that long once.
  Warming large grammars in the loading thread is left for later, if it is
  noticed.
- **Licences:** the grammars are under MIT (53), Apache-2.0 (13),
  BSD-2-Clause (3) and BSD-3-Clause (1); all need their notice. They are
  listed in `licenses/grammars.md`, generated from
  `two_face::acknowledgement`; a test fails when an update changes them.
  The file is in the crate (`include`); the release tarball and the Debian
  package do not ship it yet (task in `todo.md`).
- **Code:** the highlighter is in `src/highlight/` (`themes.rs` holds the
  syntax themes); `src/tui/highlight.rs` maps its styles to `ratatui`,
  `src/text/highlight.rs` to SGR sequences, and `src/text/fences.rs` holds
  code blocks back line by line while an answer streams. The cache keys by
  the syntax theme only now; the colours are mapped on each use, so the
  same highlighted lines serve both clients. Its line counter for tests is
  per thread. `Startup` gained `stderr_terminal`; `LineAsker` takes the
  question `Style`.

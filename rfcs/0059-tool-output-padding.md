# Padding for tool output

- RFC: 0059
- Status: done
- Milestone: none
- Spec: [`tui-conversation.md`](../spec/tui-conversation.md), "Conversation
  entries"

## Summary

The body of an open tool call (preview, expanded details, live output of a
running command, the error of a failed call) gets two cells of padding
before its text, so it stands two columns further in than today. Diffs stay
as they are. No colour changes: there is no background tint (decided by
the user).

## Motivation

Today a body is indented by two columns, the same as the rows of the
model's answer. In a long turn, command output and the answer run into
each other: the eye cannot tell at a glance where the output of a call
ends and the model's text starts. Moving the output further in separates
them without taking a row or a colour.

## Scope

In:

- Bodies of tool calls in the conversation, also inside an open group,
  except diffs.
- Copy and mouse selection ignore the padding.

Out:

- A background tint or a new theme colour key (decided by the user).
- The summary line, group lines, notices, errors, model text.
- Diffs: the body of `edit_file` and `write_file` (also a new file's
  first lines) stays as today, indented by two columns (decided by the
  user): its `+`/`-` colours already set it apart. A failed `edit_file` or
  `write_file` shows its error, and that gets the padding.
- Code blocks in the model's Markdown: the padding is only for tool calls
  (decided by the user).
- The full-screen details view.

## Design

**Layout.**

```
▾ run cargo test parse                                     ✓ exit code 0
    $ cargo test parse
    … 38 lines
    test result: ok. 4 passed; 0 failed
▾ edit src/parse.rs                                        ✓ edited …
  @@ -12,3 +12,3 @@
  - for i in 0..lines.len() - 1 {
  + for i in 0..lines.len() {
```

The text of a body starts at column 4 (6 inside an open group): the indent
of two columns as today, then two cells of padding (decided by the user).
It wraps two cells earlier than today; a wrapped row continues at the same
column. The `… N more lines` row below a cut body gets the padding too.
No padding row above or below: the conversation does not get taller.
Themes, `NO_COLOR` and ASCII symbols change nothing here.

**Drawing.** In `Conversation::call` the indent of a body that is not a
diff is four cells instead of two (`BODY_PADDING = 2`); `wrap_rows`
already narrows the text by the indent's width. Whether a body is a diff
is the same test `preview_body` makes: `edit_file` or `write_file`, not
failed.

**Copy.** The padding cells are part of the indent, so copied text is the
same as today.

## Spec changes

- `tui-conversation.md`, "Conversation entries": bodies other than diffs
  get two cells of padding; the example shows it.

## Implementation plan

1. **Padding in the conversation**
   - Status: done
   - Files: `src/tui/conversation.rs`, frame snapshots in
     `src/tui/tests/`, `spec/tui-conversation.md`
   - Result: bodies other than diffs start two cells further in, inside
     groups too; diffs unchanged; the spec says so.
   - Tests: a frame test that a command preview starts at column 4 and an
     `edit_file` diff at column 2, a failed `edit_file`'s error at column
     4; a call in an open group at column 6; wrapping at the narrower
     width; copy of a preview gives the same text as before; updated
     snapshots.

## Alternatives

- **A slightly lighter background behind the body.** Written first, then
  removed by the user: padding alone is enough.
- **A border (`│`) on the left.** Adds a column of ink on every row and
  looks busy next to diff `+`/`-`.
- **A blank row above and below the body.** Makes every open call two
  rows taller.

## Open questions

None.

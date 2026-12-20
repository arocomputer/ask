# Terminal design

Ask is the product name. Use `ask` for the executable, path and compact command label.
The CLI keeps the terminal's foreground and background colors. It uses bold for emphasis
and dims supporting text. NO_COLOR removes emphasis. TERM=dumb also disables interactive
prompts. Styling doesn't affect JSON or piped TSV.

## Layout

- Labels name actions. Hints describe the current state, such as the credential source or
  default. Avoid internal jargon in setup screens and duplicate completion messages. Distinguish
  enabling an integration from installing its application. Removing a saved key leaves
  credentials supplied through the environment in place.
- Use short, sentence-case headings. General help opens with bold `Ask` and the dim tagline
  `Background tasks, handled.` on the same line. Omit repeated help text and decorative boxes.
- Give each screen one heading. The settings menu omits a second title and confirmations for
  navigation. Action prompts keep their specific questions.
- Single-choice lists use a narrow `❙` focus bar. Its dimensions depend on the terminal font.
  Multiselect lists use only `[x]` and `[ ]` checkboxes, without a bar. The focused label is bold,
  including its checkbox in multiselect lists. Checkboxes show selection independently of focus.
  Hints appear below the list. Each model label shows its provider in dim text without repeating
  the model identifier.
- Long single-choice lists show the current position at the bottom. In model multiselect, the
  bottom line shows the selected count (`0 of 30`) before the keyboard shortcuts. The count
  covers the full list even while filtering. Search uses `>` in place of a "Filter" label.
  It omits the repeated provider title and selection confirmation.
- Esc clears a filter or goes back. Enter confirms. Ask saves each completed action separately.
- Only lists with more than seven options accept filtering. Short menus ignore typed text.
  The original list size determines whether you can filter, even as the results narrow.
- Only model multiselect shows keyboard instructions in the footer to explain checkbox selection.
  Other prompts describe the focused item and input state.
- Text fields show the end of the input and a count. For API keys of twelve characters or more,
  Ask shows the first four characters and a fixed mask that hides the key length. Shorter keys
  stay hidden. Completed prompts omit callback values. Login URLs remain intact for copying.
- Tables use columns when there is room and labeled records on phones. Prose wraps without
  truncation. Session outcomes precede activity. Progress labels stay still.
- The active prompt has its own screen region. On resize, Ask starts a fresh block to avoid
  erasing history when the terminal reflows earlier lines.

## Offline visual fixtures

```sh
node test/fixtures/terminal.ts 80
node test/fixtures/terminal.ts 40
node test/fixtures/terminal.ts 32 plain
```

These commands run the command and prompt renderers with a disposable home and synthetic
records. They cover help, models, tools, sessions and results, command errors, picker focus,
multiselect, filters with no matches, callback and secret entry, and doctor success and failure.
They don't contact any account or model. Review the output in light and dark terminal themes.

`test/base/term.test.ts` checks narrow layouts, monochrome emphasis, focus versus selection,
secret masking and piped output. You can change the wording without changing the test.

For interaction checks, use a disposable ASK_HOME and a real 32-column PTY. Navigate, filter,
paste, cancel a field, save a setting and return to the hub. Verify that the cursor and terminal
input mode are restored on exit. Static fixtures can't check these interactions.

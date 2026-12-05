# emoji-picker

Search and insert emojis by shortcode.

## What it does

Typing `:` opens a grid of emojis that the user moves through with the
arrow keys. What follows the `:` filters the grid by shortcode, name and
keyword, with shortcode hits ranked above name and keyword hits. Enter
copies the emoji to the clipboard. The host records each copied emoji, so
the empty query shows the most used ones first.

## What it uses

- Entry point: `src/lib.rs`. `define_gadget!(EmojiPickerPlugin, views:
  [PickerView])` exports the gadget and its view.
- Data: a copy of the `emojibase-data` package in `src/emojibase/`,
  embedded at compile time.
- Permission in `manifest.toml`: `clipboard`. The gadget has no settings,
  no SQL storage and no schedule. It reads the host's frecency records
  through `frecency::top-items`.
- Tests: `src/tests.rs`.

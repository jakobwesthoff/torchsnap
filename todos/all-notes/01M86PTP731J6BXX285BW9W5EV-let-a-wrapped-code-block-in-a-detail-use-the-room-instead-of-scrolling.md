---
title: "Let a wrapped code block in a detail use the room instead of scrolling in a few lines"
kind: bug
component: ui
impact: high
origin: request
tags: [ux, gpui-rewrite]
---
# Let a wrapped code block in a detail use the room instead of scrolling in a few lines

Jakob, 2026-11-24 (screenshot of the clipboard history view): the text of
the selected clipboard entry shows in a strip of three lines at the top of
the detail pane and scrolls inside it, while the rest of the pane down to
the facts (Type, Copied) stays empty. It started to stand out once the
facts moved to the bottom of the pane (b5824ab7, 0c776995).

## Problem

The clipboard view draws a text entry as `ui::code(text).wrap(true)`
(`crates/torchsnap-core/src/gadgets/clipboard/view.rs:515`). The app sizes
a code block in `content.rs`, `fn code` (around line 788):

```rust
let area = area.h(px((lines as f32 * CODE_LINE_HEIGHT).min(self.room)));
```

`lines` is the code list's row count before wrapping, so a long paragraph
with few line breaks gets the height of its few source lines, and every
row the wrapping adds scrolls inside that small box. The comment above it
states this ("With wrapping the line count is the least height; what wraps
further scrolls inside"). Read in the code at 13f2dd1f; matches the
screenshot.

## Suggested fix

With `wrap`, size the block by its wrapped height up to the room (or give
it the room whenever the wrapped text is taller than its source lines), so
it grows into the free space and scrolls only when the text is taller than
the pane. Test on the GPUI test platform: a detail with one long wrapped
paragraph and facts below draws the code block taller than three lines and
up to the facts; a short text keeps its own height.

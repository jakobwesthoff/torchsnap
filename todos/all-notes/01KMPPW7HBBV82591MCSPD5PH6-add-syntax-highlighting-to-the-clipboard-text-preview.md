---
title: "Add syntax highlighting to the clipboard text preview"
kind: improvement
component: gadgets
status: blocked
impact: low
---
# Add syntax highlighting to the clipboard text preview

The clipboard history's detail pane shows text as plain monospace. For entries holding code, JSON, XML or other structured data, syntax highlighting would make them easier to read. Polish, not a fix. In the GPUI rewrite the detail pane comes with step U5 of the gadget API plan, which adds the `code` node drawn by a new `CodeView` with the properties `text` and `wrap` only (architecture section 4.2 in the logbook's `plans/gadget-ui2/architecture.md`), so this waits for U5 and then extends it.

## Design considerations

- **Language detection**: no metadata about the source app or content type is captured (see the source app icon todo). Detection is heuristic: JSON starts with `{` or `[`, XML and HTML with `<`, and so on, or a detector crate.
- **Where it runs**: the clipboard is a native gadget, so highlighting can run in core when the detail is built, on the gadget's side of the tree, not in the UI thread.
- **How it reaches the view**: `code` carries no language or spans. Options: a `language` property on `code` that the host highlights, or highlighted spans as a new vocabulary entry. Either is an addition to the vocabulary (section 5.4), so WASM gadgets get it too.
- **Library**: a Rust highlighter such as `syntect` or `tree-sitter` with grammars; check the licence and the binary size of the exact version first (project rule). The Tauri build's candidates (highlight.js, shiki) were JavaScript and no longer apply.
- **Theme**: colours come from the app's theme tokens, light and dark.
- **Fallback**: when detection is unsure, show plain text rather than wrong colours.
- **Cost**: highlighting runs on every selection change; long entries (`DISPLAY_TEXT_MAX_CHARS` is 128 000) need a cap or caching.

## Relations

- Depends on: [Add large collections, the grid and the detail pane to launcher views](01M7V7S7GEAMJ0HYW73H71H8DN-add-large-collections-the-grid-and-the-detail-pane-to-launcher-views.md)

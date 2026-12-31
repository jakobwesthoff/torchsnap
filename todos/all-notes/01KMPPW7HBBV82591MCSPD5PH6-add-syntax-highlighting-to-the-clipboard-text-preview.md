---
title: "Add syntax highlighting to the clipboard text preview"
kind: improvement
component: gadgets
impact: low
---
# Add syntax highlighting to the clipboard text preview

The clipboard history's detail pane shows text as plain monospace. For entries holding code, JSON, XML or other structured data, syntax highlighting would make them easier to read. Polish, not a fix. The pane shows text through the kit's `code` component (`gadgets/ui-kit/src/components/code.rs`), which has the properties `text` and `wrap` only.

## Design considerations

- **Language detection**: no language or content subtype of the text is captured. Each entry stores its `primary_format` and, on macOS, its `source_app` (see the source app icon todo). Detection is heuristic: JSON starts with `{` or `[`, XML and HTML with `<`, and so on, or a detector crate.
- **Where it runs**: the clipboard is a WASM gadget. It can highlight where it loads the detail (`gadgets/app-torchsnap-clipboard-manager/src/detail.rs`, once the selection rests), which puts the highlighter and its grammars into the gadget's `.wasm`, or the host can highlight what `code` shows.
- **How it reaches the view**: `code` carries no language or spans. Options: a `language` property on `code` that the host highlights, or highlighted spans as a new vocabulary entry. Either is an addition to the vocabulary (section 5.4), so WASM gadgets get it too.
- **Library**: a Rust highlighter such as `syntect` or `tree-sitter` with grammars; check the licence and the binary size of the exact version first (project rule). The Tauri build's candidates (highlight.js, shiki) were JavaScript and no longer apply.
- **Theme**: colours come from the app's theme tokens, light and dark.
- **Fallback**: when detection is unsure, show plain text rather than wrong colours.
- **Cost**: highlighting runs on every selection change; long entries (the pane reads as far as the index does, `MAX_INDEX_CHARS` = 128,000 characters in `gadgets/app-torchsnap-clipboard-manager/src/describe.rs`) need a cap or caching.

---
title: "Lay out a large markdown view within one frame on the real text system"
kind: improvement
component: ui
status: needs-discussion
origin: implementation
tags: [gpui-rewrite, performance]
---
# Lay out a large markdown view within one frame on the real text system

A markdown text of 128 000 characters (the cap of a `Block`,
`MAX_BLOCK_CHARS` in `gadgets/ui-kit/src/text.rs`) took about 18 ms to draw
on macOS's real text system, more than one 16 ms frame at 60 Hz.
Measured 2026-11-23 on the view code of API 0.11. Wanted for the next
round of work, with the ways open (2026-11-23).

## How markdown is drawn now

- The target parses each `markdown` primitive of a checked tree once and
  keeps the documents of the session's newest tree, so an unchanged node
  is not parsed again (`crates/torchsnap-gadget-runtime/src/view_markdown.rs`).
- The launcher's owner hands the parsed `Document` to the renderer by
  the node's path (`document` in
  `crates/torchsnap-app/src/components/gadget_view/owner.rs`).
- The renderer's `markdown` (`crates/torchsnap-ui/src/primitive/markdown.rs`)
  builds a `MarkdownView` (`crates/torchsnap-ui/src/markdown/view.rs`,
  a `RenderOnce` element) from it in every frame that draws the tree, so
  layout and shaping run per frame unless GPUI's text caches spare them.
- Code is cheap because the shared `code` component is a `virtual_list`
  with one text line per row, which shapes only the rows near the
  viewport (`gadgets/ui-kit/src/components/code.rs`).

## Measurement

An ignored test built a `HeadlessAppContext` with `gpui_apple::AppleTextSystem` (real CoreText shaping, the context `torchsnap_ui::test_support::screenshot` uses) and `MetalHeadlessRenderer`, a fresh text system per run, opened a 400 x 448 pt window whose only content was the 0.11 launcher's `ViewSurface` (the code path of the detail pane then) with one node of 128 000 characters, and timed the first `Window::draw` (layout, prepaint, paint). Optimised test profile with debuginfo, Apple M4 Pro. Three process runs of 9 fresh runs each:

| Content | median | min | max | earlier test platform |
|---|---|---|---|---|
| Markdown, 128 000 chars (headings with inline code, wrapped paragraphs with emphasis, strong, code and a link, lists, a quote, a fenced Rust block, repeated) | about 18.3 ms | 16.7 ms | 20.6 ms | 3.7 ms |
| Code, wrapped, many 113-char lines | 0.15 ms | 0.15 ms | 0.18 ms | 1.1 ms |
| Code, wrapped, one 128 000-char line | 0.52 ms | 0.51 ms | 0.60 ms | not measured |

A second `draw` of the unchanged window cost the same (markdown 17.4 to 19.8 ms), so it was the work of every frame that rebuilds the content, not a cold cache. Scroll and hover frames were not measured, and a debug build is slower still.

A measurement with `TestAppContext`, which shapes no glyphs, had led to "3.7 ms is below 16 ms, no lower markdown cap"; with real shaping that conclusion does not hold.

To measure again, write an ignored test that draws a tree with one `markdown` primitive through `torchsnap_ui::primitive::TreeElement` in a window of 400 x 448 points. Build the `HeadlessAppContext` with `AppleTextSystem` and `MetalHeadlessRenderer`, as `torchsnap_ui::test_support::screenshot` does, with a fresh text system for each run. Repeat a block of headings, wrapped paragraphs with emphasis, strong text, code and a link, lists, a quote and fenced Rust until the text has 128 000 characters. Time the first and the second `Window::draw`.

## Ways (to decide)

- **Virtualise `MarkdownView` by block**: lay out and shape only the blocks near the viewport, as the code component does with rows. Nothing is cut; costs a block-height estimate for the scrollbar and keeps scroll position stable when estimates are replaced by real heights. Recommended.
- **A lower cap for rendered markdown**: cut by characters or block count (for example 32 000 characters) with a "show more" or a note; quick to build, long text is shortened.

- **Render with patine and teach it to process only parts** (raised 2026-11-23). patine is the maintainer's own Markdown renderer (repository `jakobwesthoff/patine`, crate `patine`, 2.2.3 when this was analysed and 2.3.0 on crates.io on 2026-12-26 (re-read its API and licence at the version that lands), MPL-2.0, library plus a `cli` feature). It parses with `comrak` 1.x, as `crates/torchsnap-markdown` does, and renders more than our subset: tables (with a records layout when columns would break words), task lists, callouts, strikethrough, frontmatter, and code highlighting through `syntect` and `two-face`. Its library API `render_lines_with(input, width, &RenderOptions) -> Vec<StyledLine>` returns lines of `StyledSpan { text, style }` for applications that draw their own interface. Points to settle before choosing it:
  - patine wraps at a width in terminal columns and styles with the 8 ANSI palette colours, while a view wraps proportional Inter text by pixel width and uses the app's colour tokens. Using it in GPUI needs an API level above the terminal lines, such as a block or styled-run model that GPUI wraps itself, added to patine.
  - The part processing would go into patine too: parse once and lay out or render only a range of blocks (the ones near the viewport), so the view can virtualise as the code component does.
  - The security rules of `crates/torchsnap-markdown` must hold (gadget content and the unsigned release-note feed are untrusted): raw HTML and images dropped, links only to `http` and `https`, bounded nesting depth for blocks and emphasis, control characters harmless.
  - `syntect` and `two-face` add binary size and dependencies; the licence check of AGENTS.md applies to patine's exact version and everything it pulls in.
  - Whether patine replaces `torchsnap-markdown` everywhere (release notes, gadget views, clipboard) or only in views.

Before choosing, measure the renderer's first, scroll and hover frames, and check whether keeping the laid-out blocks between frames already removes the repeat cost.

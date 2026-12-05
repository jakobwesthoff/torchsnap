---
title: "Keep the horizontal scrollbar of a code block and a long text off the last line"
kind: bug
component: ui
status: needs-discussion
horizon: next
origin: review
tags: [rendering, gpui-rewrite, ux]
---
# Keep the horizontal scrollbar of a code block and a long text off the last line

In `components-code-light` the horizontal scrollbar of the code block is drawn over the third line: the closing brace `}` sits on the scrollbar track and is partly covered. In `components-long-text-light` the scrollbar runs through the third line "Backup finished" like a strike-through, and the second line "Copied 3 of 4 folders to the external disk, 2.1 GB in 4" is cut at the pane edge, which is what the story intends (a line wider than the pane that scrolls sideways). Dark twins identical. Severity: fault, sure. Not compared on Linux.

Found in the picture review of the macOS references on 2026-12-01 (one agent looked at every reference picture on its own for render faults and implausible content; the lead verified both findings on the crops) and decided in asqr round 106 the same day.

## What the code shows (read 2026-12-01, not reproduced beyond the references)

- `Scrollbar` (`crates/torchsnap-ui/src/scroll/scrollbar.rs`) is an overlay: a horizontal bar draws inside its parent's bottom edge, over the content. On a system that hides idle scrollbars it shows only while the pointer is in the 12 px strip along that edge or drags the thumb, and fades after a pause (`FADE_DELAY`, `thumb_opacity`, `system_hides_scrollbars`, which asks `cx.should_auto_hide_scrollbars()`). A system set to always show, and `Scrollbar::always_visible`, keep it shown. Round 63 decided lists show their scrollbar only at the edge under the pointer.
- `ScrollView` (`crates/torchsnap-ui/src/scroll/scroll_view.rs`, around line 209) builds both bars and calls `always_visible()` when the axis is `OverflowMode::Scroll`; the other modes auto-hide. The code story is a `virtual_list` of rows that scroll sideways together (`gadgets/ui-kit/src/components/code.rs`, `line_list`; stories `code_story` and `long_text_story` in `crates/torchsnap-ui/tests/visual/stories/components.rs`).
- Why the macOS reference shows the bar at all was not found: either those lists run with the always-visible mode, or the test platform's answer to "hide idle scrollbars" is no (the comment in `scrollbar.rs` says GPUI's test platform always answers no, so the picture shows a bar a real Mac would hide). Check this first.

## Jakob's question and the decision to prepare

Jakob asks: should the scrollbars not be hidden when they are not needed (no pointer trying to scroll, no scrolling under way), as the Mac nearly always does? The answer to bring to him: whether the pictures show a state a real Mac never shows (a visible idle bar), and if so, whether the fix is only in the pictures (the test platform answering "hides", as `crate::test_support::scrollbars` allows) or in the controls (an overlay bar still covers the last line while it is shown, so a bar that is visible while scrolling needs the text to leave room or accept covering a line). Also decide for systems set to always show scrollbars: room under the last line (a strip of its own) or an overlay.

## Evidence

- [R13, the bar over the closing brace](_assets/01M8RP3EBCYKKX8AKGYGKFSD73-keep-the-horizontal-scrollbar-of-a-code-block-and-a-long-text-off-the/R13.png) and [the whole picture](_assets/01M8RP3EBCYKKX8AKGYGKFSD73-keep-the-horizontal-scrollbar-of-a-code-block-and-a-long-text-off-the/R13-full.png) (`components-code-light.png`).
- [R16, the bar through "Backup finished"](_assets/01M8RP3EBCYKKX8AKGYGKFSD73-keep-the-horizontal-scrollbar-of-a-code-block-and-a-long-text-off-the/R16.png) and [the whole picture](_assets/01M8RP3EBCYKKX8AKGYGKFSD73-keep-the-horizontal-scrollbar-of-a-code-block-and-a-long-text-off-the/R16-full.png) (`components-long-text-light.png`).

## Decisions

- 2026-12-01, Jakob, asqr round 106: file it (Todo anlegen). His note: "sollten die scrollbars nicht ausgeblendet sein, wenn sie nicht notwendig sind (also keine maus versucht zu scrollen oder wir gerade scrollen?) also so wie der mac das quasi immer tut?"

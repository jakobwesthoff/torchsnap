---
title: "Remove the host controls that only tests and stories still draw"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification]
---
# Remove the host controls that only tests and stories still draw

`crates/torchsnap-ui` still carries five GPUI controls from the time before the launcher's views were drawn from primitive trees: `DetailPane`, `SplitPane`, `StatRow`, `CodeView` and `TimeLabel`. No window of the app builds any of them. Their only callers are their own unit tests and the stories of the visual test. With `CodeView` goes the uniform-row half of `scroll::VirtualList`, which nothing else uses. About 2 000 lines of product and test code and several reference pictures describe controls no user can see.

## Finding

Searched with `rg -l '\b<Name>\b' crates gadgets --glob '*.rs'`; none of the five names appears in `crates/torchsnap-app`.

- `crates/torchsnap-ui/src/layout/detail_pane.rs` (168 lines, tests 191): the element `DetailPane` (lines 47 to 168) is built only in `tests/visual/stories/layout.rs:299`. The kit's `list_with_detail` and `scroll_area` draw the detail of a view now. Four free functions at the top of the file are still used: `overflows`, `half_page`, `scroll_by` and `LINE_STEP` (`primitive/report.rs:141`, `windows/launcher/view_keyboard.rs:149,187,189`).
- `crates/torchsnap-ui/src/layout/split_pane.rs` (102 lines, tests 65): `SplitPane`, `SplitShare`. Only `stories/layout.rs:276`. The kit has `DetailShare` for the same three shares.
- `crates/torchsnap-ui/src/layout/stat_row.rs` (100 lines, tests 85): `StatRow`. Only `stories/layout.rs:153`. The settings page draws its stats through `page_view.rs` (`stat_rows`, a primitive tree).
- `crates/torchsnap-ui/src/text/code_view.rs` (193 lines, tests 238): `CodeView`, `code_list`. Only `stories/scroll.rs:96,106`. The kit's `code` component (a `virtual_list` marked `reading`, or one wrapping `text`) replaced it; the spec's "Code" paragraph describes only that one.
- `crates/torchsnap-ui/src/controls/time_label.rs` lines 137 to 190: the entity `TimeLabel` with its own 60 second task. Only `stories/base_controls.rs:201`. The `time` primitive (`primitive/time.rs`) has its own entity and its own `TICK`. Still used from the file: `format_time`, `Now`, `TimeSource`, `TimeStyle`.
- `crates/torchsnap-ui/src/scroll/virtual_list.rs`: `VirtualList::uniform` and the `Rows::Uniform` arm in eleven `match`es (lines 87 to 92, 155 to 166, 203, 212, 229, 245, 278, 292, 313, 325, 445 to 461). Its only caller is `code_view.rs:73`. The console, the one real user of `VirtualList`, calls `VirtualList::variable` (`windows/console/mod.rs:187`). `row_is_in_view` and `rows_in_view` return `None` for a uniform list by contract, a case no caller has once the arm is gone.

## Why it is worth less than it costs

The case served is none: these controls draw nowhere in the product. They cost their files, about 580 lines of unit tests, five stories with a light and a dark reference picture per platform, and time in every visual run. They also mislead. A newcomer who needs a detail pane finds `DetailPane` first and builds a second look beside the kit's `list_with_detail`; `code_view.rs` keeps a `CODE_LINE_HEIGHT` that the naming survey already lists as a twin of the kit's. The todo `01M7XKCSMGJPW57B4B238XSY3Y` (expose a code view's whole text to assistive technology) asks for work on `CodeView`, a control nobody sees.

## Proposal

- Delete `DetailPane` (keep the four scroll helpers, moved to `scroll/` under a name that says what they are, such as `scroll::handle_steps`), `SplitPane`, `StatRow`, `CodeView` with `code_list`, and the `TimeLabel` entity. Rename `controls/time_label.rs` to what is left of it, the time format (`text/time_format.rs` or similar).
- Delete `VirtualList::uniform` and `Rows::Uniform`; `VirtualList` then holds a `ListState` directly and loses the eleven matches.
- Delete their unit tests, stories and reference pictures, and their lines in `crates/torchsnap-ui/README.md`.
- Check the a11y todo above: it either moves to the kit's `code` component or closes.

What breaks: nothing a user sees. The stories gallery loses five entries.

Alternative: keep one of them if a host window is about to need it (a stats row in settings that is not a tree, a code pane in the console's detail). Then name the user in the control's doc.

## Effort and risk

Small. The compiler finds every site. Check the architecture test's lists of allowed raw sizes (`crates/torchsnap-architecture/tests/architecture/sizes.rs`), which may name these files, and the reference picture folders of all platforms.

## To assess

- Is any of the five planned for a host window soon? The console's detail row or a future settings item are the candidates.
- Should the stories gallery keep a control with no product user as a showcase? I think not: the gallery is the visual test's input, and each story costs pictures.

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Holds; two details from the check: `VirtualList::uniform` is also called by a story and `virtual_list_tests.rs`, which go with it, and the crate README names these only as module examples (no entries to delete).
- Do before naming steps N1a (moves `TimeStyle` out of `time_label.rs`) and N3b (the `CODE_LINE_HEIGHT` twin in `code_view.rs`): both shrink. Rehome or close the a11y todo `01M7XKCSMG` on `CodeView`.

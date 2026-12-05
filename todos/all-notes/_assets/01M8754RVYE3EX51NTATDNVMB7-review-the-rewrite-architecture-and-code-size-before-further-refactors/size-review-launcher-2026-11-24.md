# Launcher: where the lines go, and are there enough components

Worktree `torchsnap-rw-archreview2` at 98dfbb0e. Paths are relative to `crates/torchsnap-app/src`. Counts are production lines (no tests, blanks, comments). The block is 5 947 (launcher) plus 3 938 (shared) = 9 885 lines. The brief's 8 900 is a rounding slip.

## 1. Summary

- Jakob's suspicion is half right. The gadget view is not drawn in the launcher window. It is drawn by `shared/gadget_view` (2 932 lines), a props-in component (`ViewSurface`, `InlineFrame`) that the launcher builds and places as a child. `view.rs` builds no element at all: it is the view session's state machine.
- What does sit in the launcher's own files is the composition: 571 lines in `mod.rs` (6 methods on `Launcher`) that build the card, the result panel, the view panel and the notice. That is 6 % of the block, and it cannot be used without a `Launcher`.
- The real lack of structure is inside `gadget_view`: `ViewSurface` has 22 props and one 272-line `render`; the same seven content props (markdown, images, on_images, on_link, link_focus, icons, time source) are set separately on `InlineFrame`, `ViewSurface` and `Drawer`.
- Most lines are state and logic: `view.rs` 1 605, `mod.rs` search, run, show and notices about 1 000, `view_stops.rs` 552, other window logic 1 939. Cutting the render side into more components saves about 215 new lines (2 %), not thousands.
- Recommendation: do the small dedup steps (S), then move the render side into 4 component files and give `gadget_view` one `ContentEnv` prop and a split `render`. Do the models (F6) after the layout chains. Do not turn each node kind of `Drawer` into its own component.

## 2. Inventory

Totals against 9 885: needed 9 053, oversized 423 (saving about 270, all counted in the first wave), duplicate 409 (saving about 275, of which about 215 new here and about 100 counted in the first wave), removable 0. Savings are estimates. `rg` finds a caller for every file, so nothing is removable.

Do not add the savings of the first wave twice: notices 110, sizing 60 and `LauncherNotice` vs `Banner` 100 come from `archreview-windows-report.md` and `archreview-layout-report.md`.

| Sub-area | Lines | What it does | Verdict | Estimate | Evidence |
|---|---|---|---|---|---|
| `mod.rs` types, consts, helpers | 220 | `Stop`, `Runnable`, `FooterLine`, `Address`, heights and snapshots (includes 13 lines of count difference to the script) | needed | 0 | fact pack mod.rs items 116-317 |
| `mod.rs` struct, `new`, `prepare_show`, `reset` | 339 | 39 fields, wiring of subscriptions, show and hide of the window state | needed | 0 (moves under a model) | `mod.rs:317-415`, `:434-635` |
| `mod.rs` search, run, selection, `execute` | 336 | query to search, batch merge, the run of a slot, scroll | needed | 0 | `mod.rs:807-1235` |
| `mod.rs` notices state and card sizing | 228 | three refresh methods, `notice_height`, `page_rows`, `card_room` | oversized | 170 (first wave) | `mod.rs:1235-1385`, `:1386-1538`; layout V6, windows report |
| `mod.rs` render side | 571 | `render` 104, notices 78, `render_content` 75, `render_view` 155, `view_footer` 38, inline frame and icon lookups 121 | needed 481, duplicate 90 | 45 | `mod.rs:1549-2217`; duplicates below |
| `mod.rs` icon loading and init | 157 | decode tasks, retry set, `init`, show on start | needed | 0 (moves to an icon store) | `mod.rs:2222-2341` |
| `view.rs` | 1 605 | view session: updates, selection, dwell rules, three timers, port glue, windowing, scroll | needed 1 505, oversized 100 | 60 (first wave) | no `div()` in file (`rg`); `view.rs:1284-1327` is chain V7, V8 |
| `view_stops.rs` | 552 | stops, arrows, page keys, scroll to show | needed | 0 | fact pack; its geometry overlap with `gadget_view/collection.rs` not compared |
| 14 small window files | 1 939 | view stack, mascot, content images, actions, results, session, window, confirm, announce, escape, effects, placement, inline view | needed | 0 | fact pack |
| `gadget_view/mod.rs` | 1 115 | `ViewSurface` props 201, render 272, list, grid, cell, row, accessories 466 | needed 925, duplicate 95, oversized 95 | 70 | `:173-212` (22 props), `:561-863` (one render), `:686-781` (six canvases) |
| `gadget_view/content.rs` | 1 069 | `Drawer`: one method per node kind | needed | 0 | `content.rs:350-390` (16 fields), `:517-1339` |
| `gadget_view/detail.rs`, `collection.rs`, `status.rs` | 541 | detail pane, row model, status line | needed | 0 (chain V1 to V3 counted in the layout wave) | fact pack |
| `gadget_view/inline.rs` | 207 | inline frame, 12 builder methods | duplicate 90, needed 117 | 55 | `inline.rs:120-175` vs `gadget_view/mod.rs:299-400` |
| `launcher_parts` | 667 | notice, footer, mascot, mascot overlay, slots, search row, icons | needed 533, duplicate 134 | 100 (first wave) | `launcher_notice.rs` vs `banner.rs`, windows report P5 |
| `shortcut_section.rs`, `gadget_icon.rs`, `shared/mod.rs` | 339 | settings and welcome parts | needed (not the launcher's) | 0 | `rg gadget_view`: only the launcher |

### What is rendering, logic, state (mod.rs and view.rs, 3 456 lines)

| Kind | mod.rs | view.rs | Where |
|---|---|---|---|
| Rendering (builds elements) | 571 | 0 | `mod.rs:1549-2217` |
| Window logic: search, selection, run, keys, show, sizing | about 1 060 | about 290 (open, scroll, windowing) | `mod.rs:434-1538`; `view.rs:1032-1365` |
| View session state machine and port glue | 0 | about 1 000 | `view.rs:201-1031`, `:1366-2031` |
| State types and constants | 262 | 166 | `mod.rs:1-316`; `view.rs:1-296` |
| Icon loading, init | 157 | 0 | `mod.rs:2222-2421` |

### Which parts are already components

- Library (`torchsnap-ui`): `Card`, `ListRow`, `ProgressBar`, `Scrollbar`, `SplitPane`, `BehindModal`, `GridCaption`, the text field. `render_content` and `render_view` already compose them as children.
- `shared/launcher_parts` (stateless `RenderOnce`, 667 lines): `LauncherNotice`, `LauncherFooter`, `LauncherMascot`, `search_row`, plus the stateful `MascotInfoOverlay`. The welcome window reuses `LauncherMascot` and `search_row` (`windows/welcome/preview.rs:17-18`), so this layer is shared already.
- `shared/gadget_view`: `ViewSurface` and `InlineFrame` are components in the React sense. Props in, element out, state in the caller (`DetailScroll`, `LinkFocus`, scroll, selection). The window passes 22 props.
- Window files: `confirm::modal` is a function that returns an element, and `ContentImages` is already an entity that owns state (`windows/launcher/content_images.rs`).
- Not components: the card composition, the result panel, the view panel and the notice choice. They are methods of `Launcher` that read its fields.

### Duplicates (path:line on both sides)

| Job | Place A | Place B | Lines saved (est.) |
|---|---|---|---|
| Icon from the cache for a view and for an inline frame (same body, other pixel size) | `windows/launcher/mod.rs:2087-2103` | `mod.rs:2173-2194` | 15 |
| Footer chosen from `footer_line` and hints | `mod.rs:1841-1854` | `mod.rs:1990-2001` | 12 |
| `on_images` wiring to `ContentImages::want` | `mod.rs:1930-1943` | `mod.rs:2132-2140` | 12 |
| Inline frame built with markdown, images, link focus, hover, click | `shared/gadget_view/mod.rs:635-671` | `windows/launcher/mod.rs:2108-2169` | 30 |
| Seven content props and their setters | `gadget_view/inline.rs:120-175` | `gadget_view/mod.rs:299-400`, `content.rs:350-390`, two call sites in `mod.rs:1916-1955`, `:2120-2141` | 60 (with the line above, 90 overall) |
| `ignore_released(weak.update(..))` handler closures | 23 sites in `mod.rs` (16) and `view.rs` (7), more in `view_stack.rs`, `session.rs` | | 40 |

## 3. Proposal

What a React-like launcher would be, in GPUI terms: models own the state (`LauncherModel` for query, results, stop, inline and footer; `ViewSessionModel` for `OpenedView`; icon store; notices), a presenter turns the model into a props struct, and each panel is a `RenderOnce` that takes props and returns an element. Handlers go in as one `Dispatch` handle (a weak entity with a `call` method), so a panel does not capture `cx.weak_entity()` itself.

| Component | Props | Takes over | Lines moved | Lines saved |
|---|---|---|---|---|
| `LauncherRoot` | card, confirmation, announcements, mascot, key context | `render` body `mod.rs:1549-1668` | 104 | 0 |
| `ResultsPanel` | rows, `Option<InlineProps>`, footer, scroll handler | `render_content`, `render_inline`, `result_icon` | about 190 | about 25 |
| `ViewPanel` | tree, room, caption, busy, footer, scrollbar | `render_view`, `view_footer` | about 195 | 0 until layout V5 to V8 |
| `NoticeBar` | one `NoticeView` | `render_notice*`, with the notices model | about 78 | 110 (windows report) |
| `IconStore` entity | none (like `ContentImages`) | icon cache, tasks, retry set, three lookups, `request_visible_icons` | about 210 | 15 |

Order by lines saved per effort:

1. **Handler helper** (S, about 40 lines). A `Dispatch` type with `call(|this, cx| ..)` replaces 23 closures that repeat `ignore_released(weak.update(cx, ..))`.
2. **Dedup in the render code** (S, about 40 lines): one icon lookup, one footer chooser, one `on_images` wiring (the table above).
3. **Shared inline frame builder** (S, about 30 lines): `InlineFrame::for_view(..)` used by `ViewSurface` and the launcher's `render_inline`.
4. **`ContentEnv` prop** (M, about 60 lines): markdown, images, on_images, on_link, link_focus, icons and time source in one cloneable struct, taken by `InlineFrame`, `ViewSurface` and `Drawer`. Needs step 3 first.
5. **Notices model and `NoticeBar`** (S to M, 110, first wave). Take it from the windows report; do not count twice.
6. **Move the render side out of `mod.rs`** (S to M, 0 lines, about 570 moved): `ResultsPanel`, `LauncherRoot`, `NoticeBar` now; `ViewPanel` after the layout chain V5 to V8, because its `room` prop is exactly what those steps remove.
7. **Split `ViewSurface::render`** (M, about 25 to 40 lines): `ViewColumn` (header, inline, between, list, footer, status), `SplitView` (above part and panes), and a `Measured` wrapper that replaces the six canvases `gadget_view/mod.rs:686-781`. Do it after layout V1 to V4, which rewrite the same lines.
8. **`IconStore` entity** (M, about 15 lines, 210 moved, 4 fields fewer in `Launcher`).
9. **`LauncherModel` and `ViewSessionModel`** (L, 0 lines, F6, as the windows report). The gain is headless tests. After the layout chains.

Not recommended: turning each node kind of `Drawer` (`stack`, `text`, `code`, `markdown`, `image`, `icon`, `facts`, `progress`, `time`) into its own `RenderOnce` struct. Each needs a struct, a constructor and a context bundle, which I estimate adds 100 to 200 lines. The gain is a gallery entry per node. Decide that on test and gallery needs, not on size.

## 4. Open questions for Jakob

1. Is the goal reuse (the same panel in two windows) or only a smaller `mod.rs`? Recommendation: smaller files and testable panels, not reuse. Only the launcher uses `gadget_view` and `ResultsPanel` has one place to stand. Welcome already reuses the parts that are shared.
2. Should the panels get their state as props (`RenderOnce`) or be child entities that observe a model? Recommendation: props now (matches `ViewSurface` and `launcher_parts`), child entities only if a panel needs its own focus or timers, which none does today.
3. Move `shared/gadget_view` and the launcher-only parts of `launcher_parts` under `windows/launcher` (first wave item 8)? Recommendation: yes for `gadget_view`, no for `launcher_parts` (welcome uses it).

## 5. Not checked

- Whether `view_stops.rs` (552) and `gadget_view/collection.rs` compute the same list geometry twice. They look related; I did not compare them.
- The bodies of the `Drawer` node methods in `content.rs`, and `detail.rs`. I used their sizes and signatures.
- `screenshots.rs` and the test files (outside the production count).
- Memory and render cost of more entities. No code was run.
- Dedup of state-machine code in `view.rs` 297-727 and 1366-2031 (about 1 000 lines): read at signature level only.

---
title: "Add large collections, the grid and the detail pane to launcher views"
kind: feature
component: ui
status: needs-discussion
origin: discussion
tags: [gpui-rewrite, api-design, performance, accessibility, security, ux]
---
# Add large collections, the grid and the detail pane to launcher views

Step U5 of the gadget UI and API plan.

Launcher views from step U4 hold small lists. This step lets a view show a collection of any size (the emoji picker's roughly 2 000 emoji, a clipboard history of years) without the list size reaching the WASM boundary: the author writes a plain list over the model, the host says with every call which rows it shows, and the SDK builds only those. It also adds the grid layout, the list-and-detail split, the remaining content nodes (`code`, `empty`, `image`, `markdown`) and Tab traversal, and migrates the emoji picker, the clipboard history and Cmd+Shift+V. The design is `plans/gadget-ui2/architecture.md` in the GPUI rewrite logbook (sections 4.2 to 4.5, 6.9, 6.10, 9.7, 9.8, 9.10, 14.2 "U5"). The status is `needs-discussion` because two points the maintainer must settle land in this step: D5 and O1 below.

## Scope

**Windowing** (6.9, decision D1 option A). Every count is in items (`total`, `offset`, `selected-index` on the collection node; `start`, `count`, `selected` in `host-state.collection`, a type that arrives with step U4); section headers are not counted, the host derives header rows and in a grid cell rows from the section table, which the collection always carries whole. Mechanics to build:

- `host-state.collection` carries the first item and count the host wants (what is visible plus a page of margin on both sides) and the selected key. On `open` the SDK builds the first 50 items.
- `.items(slice, key, build)` records the slice length as `total`, calls `build` only for the window and, when the host named a selected key, calls `key` over the slice to find it. `.item(item)` and `.section(title, slice, key, build)` as in 11.10.
- Inline budget: when the total is at most 300 items and the built tree stays under 1 000 nodes, the SDK sends the whole list and counts nodes while it builds; otherwise it falls back to a window. The author does not see the threshold.
- Caps: a window holds at most 512 items; the SDK stops at the node budget, the host shows the rest as placeholders and asks for the items after the last one delivered, never twice in a row for a range that came back short; a window that delivered no item shows placeholders and logs a `gadget.ui` cut.
- Scrolling or arrowing toward the edge of what the host holds marks the session "state changed" in the lane and the next drain calls `update` with the new window; a query change resets the window to the top; a `select` effect names a key and the SDK resolves it in the same render.
- The window slicer lives in the model crate and is also applied by core's `ViewHost` for native views.
- Placeholder rows: a very fast scrollbar drag shows stand-ins until the window arrives; their look is open point O1.

**Matcher filtering** (4.3, Q11, L6). `.filter_matcher()` makes the host (a list sent whole, built in step U4) or the SDK (before it windows) filter with the model crate's `nucleo-matcher` (pinned to core's version, `crates/torchsnap-core/Cargo.toml`), matching title, subtitle and `keywords`, computing highlights, ordering by score inside each section and showing its own "No matches"; gadget highlights on such a collection are dropped as a repair. The other way stays: the gadget filters itself in `update`. The host-side matcher for lists sent whole is step U4's; this step adds the SDK-side matcher before windowing and the L6 feature. The matcher is reachable in the SDK only through `.filter_matcher()`; step U0 measures the size of a built gadget with and without the call, and if the matcher stays linked either way it moves behind an SDK cargo feature `matcher`.

**Grid** (4.3, D2): `ui::grid(label, CellSize, Aspect)` with one cell box for the whole grid; minimum cell widths small 64, medium 120, large 200 points; columns 1 to 12 (10 at the launcher's 656 usable points for small); cell content is an icon (an emoji is an icon), an image or a subtree of content leaves clipped to the box; a caption line under the grid shows the selected cell's title and subtitle with highlights; Up and Down move one cell row and keep the column, Left and Right move one cell while the grid has more than one column; every section starts a new cell row. New component `ItemGrid`. Accessibility: a cell adds "row 2, column 3" to the active option (`Role::Grid` reaches macOS as an AXTable without columns, 9.10).

**Split, detail, code, empty** (4.1, 4.2, 4.4): `split` with a new `SplitPane` (shares third, two-fifths, half); `detail` showing the detail tree only while the selected key equals the tree's `for` key, else a host loading placeholder, replaced by the collection's empty state when the collection is empty; `code` with a new `CodeView` over `VirtualList::variable`; `EmptyState`. (`time` with `TimeLabel` is step U4's.) A detail is loaded by the view: it subscribes to the selection, gets `Selected` once the selection rests and renders `ui::detail(key, tree)`; there is no separate detail call.

**Inline content** (3.2): `image`, `markdown` and `code` become available as inline content with this step; until then the validator refuses them in an inline.

**Images by reference** (9.7). Sources: archive asset, the gadget's own `files/` root (new, canonicalised and containment-checked, never `sql/`, frecency or settings), bytes sent once per session under a key, app icon, Heroicon, emoji; never an absolute path or a URL. The host keeps image bytes per session by content hash and only for keys the newest accepted tree (or an older tree it still holds) names; the SDK sends at most 32 MiB of new image bytes per `view-update` and forgets a key when its tree does not name it; caps in 9.2 (8 MiB per image, 32 MiB live per session, 64 keys per tree, 4096 x 4096 pixels and 64 MiB allocation checked from the header). The refusal of paths with a `..` segment, a leading slash, a backslash, a drive letter or a `:` before the first `/` is built earlier, in the conversion of step U3 or U2; this step uses it for its image sources. A box decode next to `decode_square` (`crates/torchsnap-ui/src/image.rs`) reads with an `ImageReader` and `Limits`, uses the Triangle filter for large downscales; one running decode per gadget with 8 queued, decoded pixels counted per gadget per second, a gadget whose decode hung gets no more decodes for the process, and the decoded-image cache gets a share per gadget. Today's raster path has no limits (`load_from_memory_with_format`, then `into_rgba8` and a Lanczos3 resize), so a few-KB file declaring 11 000 x 11 000 pixels decodes to about 480 MiB. This step also gives each source a share of the image pool so one hanging decode cannot take it (the pool has two uninterruptible threads, ADR 0102); see the related todo below.

**Markdown** (9.6, Q24): parsed once in core right after `validate` by a small host-only crate that core and `torchsnap-ui` both use (the parse moves out of `crates/torchsnap-ui/src/markdown/parse.rs`); core puts the links into the action table as `<path>#link<n>`; opening checks the gadget's `[permissions.opener] schemes`; a focused link shows "Opens <host>" in the footer; the link host rule (scheme http or https, authority parsed, userinfo refused, host non-empty and ASCII, no backslash, at most 2048 bytes) belongs to the validator built earlier, not to this step.

**Focus and keys** (9.8, Q10, Q17): Tab and Shift+Tab walk the launcher in visual order (query field, a notice's buttons, the session's tab stops in tree order, back to the field) with one `FocusTrap` on the launcher's content; while focus is inside gadget content the launcher root's `key_context()` adds `surface_focus` and omits `slot_primary`, and the moved bindings require `Launcher && !surface_focus`; Ctrl+D and Ctrl+U scroll the detail while it overflows and the footer shows both keys then.

**Migrations**: the emoji picker behind `:` (grid of small square cells whose items carry emoji icons, `.filter_matcher()`), the clipboard history (rows list with a detail pane and its image preview) and Cmd+Shift+V (the shortcut returns `open-view`); removes the clipboard's view messages and its `MessageSink` use.

## Breaks

No build breaks, inside or outside the repository (none exists outside before step U7). This step adds no WIT type; the tree properties, node kinds and `host-state` fields it uses are properties or open records (section 14.2 "U5").

## Decisions

- 2026-11-20, maintainer: windowing is option A, the host says which rows it shows and the SDK builds only those (D1); the look of placeholders needs a design (O1).
- 2026-11-20, maintainer: the grid is as proposed, one cell box per grid from size class and aspect, the host fits the columns, a caption line (D2).
- 2026-11-20, maintainer: the launcher's room stays 448 points (Q9); Ctrl+D and Ctrl+U scroll the detail (Q10); both ways of filtering stay (Q11); relative times kept current once a minute (Q14); Tab walks the launcher's stops and comes back to the field (Q17); a focused link's target shows in the footer (Q24).
- 2026-11-20, lead: the matcher is reachable only through `.filter_matcher()`, measured in U0, a cargo feature if needed (L6).

## Open questions

Both need the maintainer before the step is built; status stays `needs-discussion` until they are settled, then the todo is rewritten to the outcome.

- **D5: rows taller than one line.** Today a row is 56 points with a title and one subtitle line. A notes gadget wants a title and a two-line excerpt, a mail-like gadget wants sender, subject and a preview line. The host can scroll through 10 000 rows without having them because every row has the same height, so item 71 sits at 71 x 56. Options (6.9): (a) keep one height, longer text goes to the detail pane; (b) a row class per collection, such as `.rows(ui::RowSize::Double)` with proposed `single` 56, `double` 76, `triple` 96 points, and a table of runs (class, count) for mixed heights only if a gadget needs them; (c) each row as tall as its content, measured while drawing, which makes the scrollbar jump as estimates are corrected and PageDown move by a guess, and leaves filter text and highlights without a defined place. The architecture recommends (b) with one class per collection and never (c). Unverified: whether GPUI's `list` estimates unmeasured items at the pinned version. The proposed heights of 76 and 96 points are first values.
- **O1: what placeholder rows look like** during a very fast scrollbar drag through a long list. Candidates: grey bars where the text will be, empty rows, or rows with only the icon slot. The architecture recommends deciding in this step with renders of two or three looks.

Verify during the work (section 17): whether `uniform_list` or `list` fits the grid's whole-row paging and can show placeholders for items not held; scrolling content above a collection together with a windowed list (4.5); the proposed sizes (cell widths, header row 28 points, the 300-item inline budget); the clipboard's 2048-pixel preview under the 8 MiB cap for real screenshots, never tried against a real clipboard history; that a tree near the 2 MiB text cap does not stall GPUI text layout on the main thread; that the linker drops `nucleo-matcher` from a gadget that never calls `.filter_matcher()`.

## Done when

- Windowing tests: a list of 10 000 items crosses as one window of at most 512 items; a list of 300 items or fewer under 1 000 nodes crosses whole; a window that delivers nothing logs one cut and is not asked for twice; a `select` effect resolves in the same render; a query change resets the window; the matcher filters in the guest before it windows.
- Grid, split, detail: row and column arithmetic for every size class and aspect; a detail whose `for` key differs from the selection shows the loading placeholder; the Escape and key-routing tables of 9.8 and 9.9 for focus inside content.
- Images: a 20 KB PNG declaring 30 000 x 30 000 pixels is refused before allocation; every path refusal of 9.7; the per-update and live-byte caps; a gadget that bypasses the SDK meets the host's refusal.
- App and accessibility: role and label per new component, VoiceOver walks the emoji grid with row and column, the clipboard detail scrolls with the arrows while focused.
- In-app check that the clipboard detail and the emoji grid stay inside the launcher's frame; the two cases of section 6.10 work in the app: navigating the clipboard detail and a dynamic search inside a view.
- `just fullcycle` green; `CHANGELOG.md` entry under `[Unreleased]`; torchsnap-docs `next` updated.

## Relations

- Part of: [Rebuild the gadget API and gadget UI on one declarative model](01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md)
- Depends on: [Add launcher views with lists driven by gadget sessions](01M7V7QKZ85R1RE17W56QA63AQ-add-launcher-views-with-lists-driven-by-gadget-sessions.md)
- Relates to: [Give each source a share of the image pool so one hanging decode cannot take it](01M7TY9YCSEVP2BGT1BPYZE8S5-give-each-source-a-share-of-the-image-pool-so-one-hanging-decode-cannot.md), this step carries its work
- Relates to: [Bound the size of untrusted raster image decodes](01M7V2GJ99G0HSEB76XVR03J8F-bound-the-size-of-untrusted-raster-image-decodes.md), the box decode with its `Limits` is this step's

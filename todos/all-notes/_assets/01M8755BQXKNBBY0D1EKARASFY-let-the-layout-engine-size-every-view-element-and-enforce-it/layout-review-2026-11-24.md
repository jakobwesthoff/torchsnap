# Architecture review, step layout: hand-computed geometry

Commit read: 758b26720 (worktree torchsnap-rw-archreview). Fact pack: plans/archreview-layout-facts.md (384 lines, 82 files). Todo: 01M8755BQXKNBBY0D1EKARASFY.

## 1. Summary

- Most of the 384 hits are allowed: design tokens, text measurement, reads of bounds for hit tests, scroll and paint, and list windowing.
- The violations form three chains: the gadget detail (room minus constants, derived width, facts height), the split's above cap, and the launcher card (room from page rows and a sum of constants, passed down as a fixed height).
- All five known sites of the step todo are still in the code, at moved line numbers.
- Recommendation: fix the detail and split chains first (M each), then the image and scroll caps, then the launcher card (L). The card needs one decision from Jakob first: may the window size come from row counts?
- Enforce with new source rules in crates/torchsnap-app/tests/architecture.rs: ban `fit_content`, ban the `room` name outside an allowlist, ban heights built by summing `*HEIGHT` tokens, ban `.h/.max_h/.w(px(...))` with arithmetic outside an allowlist.
- Effort: about L overall.

## 2. Inventory

Verdicts: violation, allowed, unclear. Effort only for violations. Evidence is repo-relative path:line at 758b26720, fact pack lines marked FP.

### 2a. Violations

| # | item | evidence | effort | replacement (one line) |
|---|---|---|---|---|
| V1 | Detail body room = keyed.room minus above, borders, padding, tail gap and tail height, floored at text_body; passed to body via with_room | crates/torchsnap-app/src/shared/gadget_view/detail.rs:262-274 (FP 147-148) | M | Body is a flex_1 min_h_0 column, facts a flex_none child at its end; no room value |
| V2 | Tail height = divider + gap + facts_grid_height(count, inner_width) + padding | crates/torchsnap-app/src/shared/gadget_view/detail.rs:92-100; content.rs facts_grid_height and fact_columns (content.rs:96-98) | M | Facts as a flex-wrap or grid element at natural height; the tail height is not computed |
| V3 | Detail inner width = split width minus list width minus divider minus borders and padding, derived from LIST_WIDTH times share | detail.rs:39-43 (helper), 132-135 (list_width fallback LIST_WIDTH * fraction) | M | Pane width comes from the split's flex; nothing derives it. Only V2 needs a width, and V2 goes |
| V4 | Above part capped at room minus one row, row from split_room(room, room, layout).pane | crates/torchsnap-app/src/shared/gadget_view/mod.rs:807-822 (cap at 822, row at 813-816) | M | Above part flex_none, list pane flex_1 min_h_0 with a one-row floor by flex, no cap |
| V5 | View root height = room | gadget_view/mod.rs:856 `.h(px(self.room))` | L (chain) | Content area flex_1 min_h_0 in the card; see V6 to V9 |
| V6 | Card content area height = room | crates/torchsnap-app/src/windows/launcher/mod.rs:2008-2015 `.h(px(room))` | L (chain) | Flex child of the card; window size stays in code (decision Q1) |
| V7 | View room = page_rows * row height minus caption | launcher/view.rs:1316-1325 (view_room) | L (chain) | Remove; the list reads its viewport after layout |
| V8 | List room = view room minus measured height of the part above | launcher/view.rs:1305-1311 | M (chain) | Remove; use the list's measured viewport |
| V9 | Rows per page = (room minus SearchRow.HEIGHT, notice, 1, inline, LauncherFooter.MAX_HEIGHT) / row height | launcher/mod.rs:1441-1446 (page_rows); notice_height and inline_height at 1386 | L | Virtual list measures its own viewport after layout (the on_measure pattern already used in inline.rs:176 and 259); page size set one frame later |
| V10 | Card room fixed from work height minus CARD_TOP_OFFSET and BOTTOM_MARGIN, and from full-page card height | launcher/mod.rs:1454-1464; windows/launcher/placement.rs:30-31 | see Q1 | Depends on Q1; the window size is the one input layout cannot give |
| V11 | Image box max width = room times 4/3 on the speech wrapper | crates/torchsnap-app/src/shared/gadget_view/content.rs:466-474 (value at 473) | M | Image node w_full with aspect_ratio; the cap comes from the parent's height |
| V12 | Image box: max width room times 4/3, aspect 4:3, max height = room | content.rs:1037-1046 | M | aspect_ratio plus max height from a flex-grown parent (needs the absolute-child trick from the todo, since a flex-grown box is no definite height for a percent height) |
| V13 | Inline frame draws with room = INLINE_MAX_HEIGHT, which feeds V12 | crates/torchsnap-app/src/shared/gadget_view/inline.rs:195 | M (with V12) | Same as V12 |
| V14 | Scroll area height capped at room (fit_content) | content.rs:767, 791 | M | Scroll area flex_1 min_h_0; a natural height comes from flex shrink, not a cap |
| V15 | Code block height capped by min(room) | content.rs:840 (the lines times CODE_LINE_HEIGHT part is windowing, see 2b) | S | Cap by the flex parent's max height, not by room |
| V16 | List width = LIST_WIDTH times share; grid columns fitted to LIST_WIDTH minus GRID_INSET | launcher/view.rs:376-380, 428-434; passed at launcher/mod.rs:1949 | M | Grid columns from the measured width of the list pane (on_measure) or a flex-wrap of cells |
| V17 | Console toolbar hint strip height from HINT_LINES, KeyCap.HEIGHT, gaps and 8 px paddings | windows/console/mod.rs:118-119, 612 | S | Strip height from its content (padding and flex-wrap gap) |
| V18 | Welcome mascot offset = MASCOT_SIZE minus FEET_DEPTH as a top margin | windows/welcome/preview.rs:88 | S | Position from the card's bottom edge (absolute bottom anchor); FEET_DEPTH stays as a token |

### 2b. Allowed

| item | evidence | reason |
|---|---|---|
| Virtual list window: scroll_extent, scroll_to_show, page_down/up, max_scroll, view_stops math | launcher/view.rs:444-586, 1137-1296, 1399-1685; launcher/view_stops.rs:337-498; launcher/actions.rs:209-214 | List windowing (the one accepted number). Its room input has the violation source V7 to V9 |
| list_viewport(scroll, room) and built(geometry, scroll, room) | gadget_view/mod.rs:291-292, 903-906; gadget_view/content.rs:1034 area | Windowing input |
| Lines times CODE_LINE_HEIGHT as the virtual code list's extent | content.rs:840 (left part) | Extent a virtual list needs before measuring |
| Scroll-area and paging reads of bounds | content.rs:336; layout/detail_pane.rs:35-43, 118; gadget_view/mod.rs:722-755; scroll/source.rs:33-71; scroll/scrollbar.rs:293-296 | Reading bounds after layout for scroll-to-visible and paging |
| Hit tests, IME, cursor, selection geometry, paint in measured bounds | controls/slider.rs:313-314; text/text_field.rs (all 30 hits); markdown/link_box.rs:31-93 (a11y rect too); focus_ring.rs:95-222; launcher_mascot.rs:54-109; controls/testing.rs | Allowed by the step's rule (reads and paint inside measured bounds) |
| Image decode size from bounds | gadget_view/content.rs:1017-1021 | Reads the laid-out box for decode |
| Text measurement for column widths | scroll/columns.rs:281-303 (measure), 220, 399, 451; windows/console/mod.rs:974-980; console/rows.rs:976 area | Text measurement for a column the virtual list needs |
| Design tokens as fixed sizes of their own | all `pub const HEIGHT/WIDTH/PADDING/…` in controls/*.rs, layout/*.rs, list/*.rs, theme/metrics.rs:61, sidebar.rs, row.rs, stat_row.rs, section.rs, banner.rs, badge.rs, tag.rs, switch.rs, segmented_control.rs, select.rs (DEFAULT_WIDTH), markdown/view.rs:38, text/code_view.rs:31-34, icon.rs:48, icon.rs:109 (glyph ratio), gadget_view/status.rs:20, gadget_view/inline.rs:39, gadget_view/mod.rs:64-120 (LIST_WIDTH as a split token), settings/page_view.rs:103-104, settings/pages/developer.rs:140, gadgets.rs:57, welcome/mod.rs:74, emblem.rs:64-83 | Constants that are the sizes themselves. Only their summed use is a violation (see V9, V17) |
| Fixed control heights of tokens | console/mod.rs:719, 755 (TOOLBAR_HEIGHT 40); gadget_view/content.rs:1214, 1223, 1271 (text line height); settings/install/modal.rs:218 (size + 4 line height) | Token or text metric |
| Focus ring room in the install modal | settings/install/modal.rs:135-137 (max_h BODY_MAX_HEIGHT + 2 REACH, padding REACH, margin -REACH) | Ring room (REACH) plus a scroll cap token |
| Switch thumb travel from animation progress | controls/switch.rs:114 | Animation progress, not a layout position; layout alone cannot animate |
| Console row ESTIMATED_ROW_HEIGHT | windows/console/mod.rs:92, 199 | Virtual list estimate for unmeasured rows |
| Shimmer band from measured width (paint only) | loading/mod.rs:168, 202-206 | Paint inside measured bounds. Skeleton widths are tokens (35-39) |
| Overlay placement by window and trigger bounds | popover.rs:168, 198-206, 250 | Reads measured trigger bounds. Its max height is in 3 (unclear) |
| Tooltip, modal, sidebar, banner, row, key cap tokens | overlay/tooltip.rs:30-32; overlay/modal.rs:107; layout/sidebar.rs:41-95; layout/banner.rs:54-56 | Design tokens |
| Gallery text field frame | gallery/text_field.rs:19-20 | Gallery harness token |
| False hits | file_log.rs:492, 525 (log rotation room); assets.rs:119 (font system); svg_policy.rs:126 (error text); launcher/screenshots.rs:666 (comment) | Not geometry |
| Test harness sizes in production module | gadget_view/screenshots.rs:31-33, 76, 447 (CAPPING_ROOM 260), 219 | See 2c |

### 2c. Unclear

| item | evidence | what decides it |
|---|---|---|
| Window and card frame sizes from work height and rows (WINDOW_WIDTH, CARD_WIDTH, SHADOW_PADDING, window bounds) | launcher/mod.rs:105-108; launcher/window.rs:41-46; placement.rs:20-31; shell/present.rs:53-58; settings/window.rs:36; welcome/window.rs:28; update/mod.rs:257; console/mod.rs:466 | Q1. If window size is a legitimate root input, these are allowed and V5 to V10 keep only the inner chain |
| Popover max height = min(wanted, room below or above trigger) | overlay/popover.rs:63-72 | Whether GPUI's anchored element offers a flip or a max-height from the window. Not checked in this review (no GPUI source read). If not, keep as placement code and allowlist it |
| Emblem picture zoom: absolute image at left = -x*scale, size = SOURCE_SIDE*scale | settings/pages/emblem.rs:327-332 | Whether the zoom can be a transform of a laid-out box. The box size is laid out; the picture size is a formula, not from its box. Read emblem.rs around line 300 and its tests before deciding |
| Settings screenshot placeholder UNLOADED_HEIGHT 900 | settings/screenshots.rs:368 | Not read. Decides whether the box keeps layout before the image size is known (could be aspect-ratio from the image's own size) |
| Grid cell box w and h from GridGeometry | list/item_grid.rs:156-157 | Not read. Height is a windowing input (allowed). Width may be a violation (flex with relative widths) |
| Gadget screenshots harness room (gadget_view/screenshots.rs:63-115, 447, 76) | harness module in production source | Whether the render harness counts as production. Recommend an allowlist entry, since the rule is about product layout |

## 3. Known sites (step todo)

| todo entry | status at 758b26720 |
|---|---|
| shared/gadget_view/detail.rs ~258: detail room minus constants, feeds the image cap | Still there, now 262-274 (V1). The todo fix did not remove it |
| shared/gadget_view/detail.rs ~130: detail width derived from list width | Still there, now 132-135 and helper 39-43 (V3) |
| shared/gadget_view/mod.rs ~806-813: split above part capped at room minus a row | Still there, now 807-822 (V4) |
| shared/gadget_view/content.rs ~469, ~1020: images capped by room times 4:3 and max_h(room) | Still there, now 473 (V11) and 1044-1046 (V12). Inline frame feeds it (V13) |
| shared/gadget_view/content.rs ~758: scroll areas fit_content(room) | Still there, now 767 and 791 (V14) |
| Unknown others (todo asks for a search) | Found: V5 to V10, V15, V16, V17, V18. Search done on the fact pack, not on the whole tree |

The wrapped-code fill from the todo's fix (content.rs 796-804 flex_1 with a floor of three lines at 838) is present and is the pattern to copy.

## 4. Proposal

Order, with what each step needs first.

1. Decide Q1 (window size). It gates V5 to V10 and the enforcement wording for the window module.
2. Write the rule as an ADR in the rewrite repo's ADR folder: layout comes from the layout engine. Accepted exceptions: list windowing (V-allowed in 2b), reads of bounds after layout for hit tests, scroll, paint and decode, text measurement for widths the list needs, design tokens, and whatever Q1 and Q2 decide. Each exception with its reason (the todo asks for this).
3. Fix the detail chain first (V1, V2, V3), then V4 (above cap). Replace the tests that pass a synthetic room (gadget_view/tests.rs, helpers detail_room_of at 1517 and 2044, and the width contract test at 1736-1762) with tests on the real launcher geometry where the content is larger than the space. Each conversion gets at least one test for the default and one for content larger than the space, per the project's test rules.
4. Image and scroll caps (V11 to V15). Needs the GPUI note from the todo: a flex-grown box is no definite height for a child's percent height, so use an absolute size_full child of the grown box. One small GPUI test per pattern before converting all of them.
5. Launcher card chain (V5 to V10, V16). Largest step. Measure the list viewport after layout and set the page size one frame later. Expect a visible one-frame change of page size on first open; test it. This is where the todo's "the conversions may reveal reusable components" applies.
6. Smaller ones in any order: V17, V18.

Enforcement (architecture test)

The file crates/torchsnap-app/tests/architecture.rs already reads source text, has rules as plain functions and planted tests that show each rule fires. Add a geometry section with these rules. They are text rules, so they miss a value passed through a variable; the review checklist covers that gap.

- Rule G1, ban `fit_content(` in production code outside the ScrollView itself (crates/torchsnap-ui/src/scroll/scroll_view.rs). Covers V14.
- Rule G2, ban the identifiers `room`, `*_room` and `split_room` in production code, except in an allowlist of (file, function) pairs for list windowing: launcher/view.rs (scroll and page functions), launcher/view_stops.rs, launcher/actions.rs, gadget_view/mod.rs list viewport and built(), and the code block's extent in content.rs. Also the allowlisted test harness modules if Q4 says so. Covers V1, V4, V5 to V8, V11 to V13, V15 at the name level.
- Rule G3, ban a sum of `HEIGHT` tokens inside a height argument, for example `\+ [A-Za-z_:]*HEIGHT` or `[A-Za-z_:]*HEIGHT\s*\+` outside the `const` definitions. Covers V9 and V17.
- Rule G4, ban arithmetic inside `.h(px(`, `.max_h(px(`, `.min_h(px(`, `.w(px(`, `.max_w(px(`, `.size(px(`, `.mt(px(`, `.ml(px(` when it contains `-`, `*` or `/` with a non-literal operand, outside an allowlist. Allowlist: token definitions, switch.rs:114 (animation), settings/install/modal.rs:135-137 (ring room), emblem.rs:330-332 until Q4 is decided. Covers V15, V18 and part of V11, V12.
- Rule G5, ban `measured`/`bounds` values written back into a `.w(` or `.h(` argument (a feedback loop from a previous frame into layout). No current hit beyond the allowed paint of loading/mod.rs; this is a guard for the future.

Each rule needs a planted test in the architecture file, matching the existing convention. The allowlist lives in one constant per rule with a reason comment, so an entry cannot be added silently.

Limits: G2 flags the name `room`, which windowing also uses, so the allowlist is large. A later step can replace the name with a typed input (for example a `ListWindow` type) that only the windowing code can build. That is a cleaner enforcement and removes the name rule. Effort S for the rules, M for the typed window.

## 5. Open questions for Jakob

Q1. Is the window size an accepted exception?
- Recommendation: yes. GPUI cannot size a window to its laid-out content before layout, and the card code already says AppKit keeps the bottom edge on resize (launcher/mod.rs:1449-1453). Allow window sizing in code as one documented input, and make everything inside it flex.
- Reason: without this, V5 to V10 have no clean end state.

Q2. Strictness of G2: name-based ban with an allowlist, or the typed window type first?
- Recommendation: name-based rule now (S), typed window type as a later step (M). The name rule catches the current shapes and costs little.
- Reason: a typed window is cleaner but changes the list API, which is a larger decision.

Q3. Does the gadget screenshot harness count as production for the rule?
- Recommendation: allowlist it. It renders test scenes at fixed sizes on purpose.
- Reason: the rule is about product layout.

Q4. Emblem picture zoom (settings/pages/emblem.rs:327-332): is a computed zoom acceptable?
- Recommendation: decide after reading emblem.rs near line 300 (not read here). If the zoom has no layout equivalent, allow it with a reason and keep it on the G4 allowlist.
- Reason: taste or product call on the emblem.

## 6. Not checked

- The 384 lines were read by targeted reads and by the fact pack's context, not each file in full. Items marked unclear in 2c were not decided.
- Not read: settings/screenshots.rs around 368, list/item_grid.rs around 156, controls/testing.rs in full, gallery harness, emblem.rs around 300, settings install modal beyond 135 and 218.
- GPUI source was not read. Claims about GPUI's anchored element (popover flip or max height), percent heights, and aspect_ratio behaviour rely on the todo's note and the code, not on the GPUI API.
- The fix commits named in the todo (7931d1eb, 078eadd8 on rw-codefill) were not checked against 758b26720. The code at 758b26720 has the wrapped-code fill (content.rs 796-841), so the fix is present in some form.
- No tests were run; nothing was compiled, as the brief requires.
- Line numbers are at 758b26720. They will drift.

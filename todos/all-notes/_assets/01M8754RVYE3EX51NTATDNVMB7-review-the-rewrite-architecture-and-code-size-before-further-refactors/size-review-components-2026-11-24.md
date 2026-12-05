# Components review: torchsnap-ui and the non-launcher windows

Worktree torchsnap-rw-archreview2 at 98dfbb0e, read only. Paths are repo-relative. "Fact pack" is plans/archreview2-components-facts.md. Nothing was built or run. All line savings are my estimates.

## 1. Summary

- The doubt is half right. Windows are not long div chains: only about 1 300 of 7 867 window lines (17 %) build elements by hand. The rest is models, state, words and accessibility. torchsnap-ui already composes (Select uses Popover, ScrollView and Button; ConfirmButton and CopyButton use Button; ErrorDetails uses CopyButton; Modal uses Button).
- What is missing is the middle layer. There is no text component for the type scale (81 hand-built size, line height and colour triples), no `v_flex`/`h_flex`, no switch row, no settings page frame, and several parts exist twice (permission list, hint strip, icon, tag and badge, tab-stop button).
- A finer split would remove about 650 to 800 lines of 22 025 (3 to 3.6 %), mostly by structure, in line with the first wave. It is a quality fix for drift and duplicates, not a size fix.
- It does not widen what GPUI Kit can replace. The overrides come from our tokens, fixed line heights and shared `Accessible`, not from how our components are cut. The Kit gain stays the 2 000 to 2 500 lines of the Kit report.
- Recommendation: do the small steps in section 3 (A to I), skip a big redesign. Decide on the standalone `Checkbox` (no production caller).

## 2. Inventory

Block total 22 025 production lines (ui 14 158, windows 7 867).

**needed 17 294, oversized 3 987 (saving about 540 from rows below), duplicate 651 (saving about 185), removable 93 (saving about 65 plus about 25 gallery lines).**

The line savings of cross-cutting items (text component, flex helpers, switch row) are counted in the oversized rows they fall in, so the rows do not add up to section 3 exactly (section 3 discounts overlap).

### How I measured question 1

Script `scratchpad/ar2/measure.py`: take production text (cut at `#[cfg(test)] mod`), find every `div()` and `Accessible::x()` start, extend each to the end of its expression (balanced brackets, stop at `;` or `,` at depth 0), count the non-blank, non-comment lines in the union. Same for constructor calls of torchsnap-ui components (`Button::new`, `Section::new`, ...). Lines of a ui call nested inside a div chain count as div lines, so the ui share is understated.

| window | prod lines | hand-built (div chains) | ui calls outside divs |
|---|---|---|---|
| settings | 4 528 | 647 (14 %) | 398 |
| console | 1 883 | 281 (15 %) | 59 |
| welcome | 847 | 280 (33 %) | 31 |
| update | 609 | 98 (16 %) | 16 |

Per file, the large ones: gadgets.rs 257 of 700, install/modal.rs 112 of 356, welcome/mod.rs 271 of 570 (48 %), console/mod.rs 149 of 846, console/rows.rs 132 of 537, update/body.rs 92 of 205, general.rs 49 hand-built and 127 ui-only of 450, page_view.rs 53 and 71 of 945, developer.rs 16 and 65 of 207.

State is not in the windows: ConsoleModel (console/model.rs, 335), WelcomeModel (welcome/model.rs, 113), GadgetsModel, SettingsModel and the update model are separate entities, and the views hold focus handles and scroll state only. That part is already React-like (state in models, views as functions of it).

Windows do own a few controls: `choice` and `dots` (welcome/mod.rs:610, :655), `hint_strip` and `filter_frame` (console/mod.rs:601, :913), `field_frame` (settings/page_view.rs:861), `EmblemLink` (settings/pages/emblem.rs, a one-off animated link).

### Table

| sub-area | lines | what it does | verdict | estimate | evidence |
|---|---|---|---|---|---|
| ui root: svg_policy | 874 | rebuilds untrusted SVG icons to an allow-list | needed | 0 | fact pack; no Kit counterpart (Kit report). Size not examined (section 5) |
| ui root: image, keys, a11y, a11y_text, actions, traits, roving, assets, focus_ring, icon, released, lib, prelude | 1 376 | decode cache, key vocabulary, shared `Accessible`, focus ring, assets | needed | 0 | fact pack lines 7-47 |
| ui controls: shortcut_recorder, shortcut_combo, shortcut_keys, key_cap | 590 | record and show shortcuts | needed | 0 | state machine split from GPUI (shortcut_combo.rs) |
| ui controls: slider | 328 | slider with drag and keys | needed | 0 | |
| ui controls: button, segmented, confirm, filter_pill, time_label, copy, disclosure, switch, drop_zone, progress, error_details, interaction, mod | 1 501 | small controls; ConfirmButton, CopyButton, ErrorDetails compose lower ones | needed | 0 | confirm_button.rs and copy_button.rs call `Button::new`; error_details.rs calls `CopyButton::new` |
| ui controls: select | 544 | select with popover, multi mode | oversized | 40 | one `render` fn of 350 lines (select.rs:456-810) holds state set-up, trigger box, option row and marker; trigger box repeats the frame of page_view.rs:875 |
| ui controls: checkbox | 93 | standalone checkbox | removable | 65 (+25 gallery) | `rg Checkbox` finds only ui tests and gallery; Select uses only `check_box` (checkbox.rs:69), which stays |
| ui controls: badge + tag | 167 | tinted small labels | duplicate | 50 | both use `Tone`, both draw text on a 15 % tint (badge.rs:29, tag.rs:63). One component with `filled` and `described` |
| ui layout: sidebar, hint_bar, row, detail_pane, empty_state, split_pane, section, stat_row, window_chrome, search_row, card, row_note, selectable | 1 353 | layout components | needed | 0 | Section calls `Row`; Sidebar uses `ScrollView`, `RingGroup`, roving |
| ui layout: banner | 199 | message bar, action and dismiss | oversized | 30 | hand-builds two buttons (banner.rs:163-196) with `tab_stop_button` instead of `Button` |
| ui layout: mod.rs (`tab_stop_button`, `Handler`, `is_activation`) | 51 | tab stop with ring | duplicate | 25 | same job as controls/interaction.rs:94 `interactive`; `Handler` is declared twice (layout/mod.rs:42, interaction.rs:21). Users: banner, sidebar, disclosure |
| ui list: list_row, item_grid, placeholder, section_header, mod | 619 | result list parts | needed | 0 | |
| ui list: list_icon | 77 | 36 px icon box | duplicate | 50 | same enum and render as icon.rs:30-123 (hero, fallback, emoji, image); differs by box 36 and inner 28 |
| ui loading, markdown, motion, overlay, scroll, text, theme | 4 698 | loading, markdown view, tween, modal, popover, tooltip, scrollbar, virtual list, columns, text field, editor, theme | needed | 0 | `Metrics.text_*` exist (theme/metrics.rs:38-45) but only markdown/view.rs and gadget_view use them; 44 raw `text_size(px(..))` in ui. Cost is in the callers (section 3 A), not here |
| ui gallery | 1 888 | stories | needed | 0 | first-wave gallery report; shrinks 25 lines with checkbox |
| settings: page_view + values | 1 001 | data-driven page renderer | needed | 15 | composes Section, Row, Switch, Slider, Button, StatRow. `message_note` (page_view.rs:1015) repeats `RowNote` (row_note.rs:39), adds a fade |
| settings: mod, navigation, destination, window, routes, sources | 733 | window shell, sidebar, routing, page sources | needed | 0 | |
| settings: pages/gadgets | 700 | Gadgets page | oversized | 120 | `render_row` hand-builds tile, name line, text column (gadgets.rs:405-552); 10 text triples; four `div().debug_selector().opacity().child(banner)` wrappers (:743, :768, :794) although `Banner::dimmed` and `selector` exist |
| settings: pages/general | 450 | General page | oversized | 90 | four times Row + Switch + write closure + `on_label_click` (general.rs:352-394, 440-470, 485-510); five pages repeat the page frame |
| settings: pages/gadget | 274 | one gadget's page | oversized | 40 | page header and enable row (gadget.rs:66-110) |
| settings: pages/developer | 207 | Developer page | oversized | 35 | `flag_row` (developer.rs:163) is a switch row |
| settings: pages/host_pages, pages/emblem, pages/mod | 540 | page declarations, emblem link | needed | 0 | |
| settings: install/modal | 356 | install review modal | duplicate | 60 | `group_block`/`entry_block` (modal.rs:286-396) render permission groups like `permission_list` (gadgets.rs:652-702) from the same `PermissionGroup` |
| settings: install/review, bars, mod | 310 | review data, drop zone, restart bar | needed | 0 | |
| console: mod.rs | 842 | console window | oversized | 80 | `hint_strip`, `hint_accessible`, `hints_accessible` (mod.rs:578-635, about 58 lines) repeat `hints_bar`/`hint` of layout/hint_bar.rs:151-215; toolbar and counters hand-built; 4 text triples |
| console: rows, model, keys | 1 041 | row renderer, model, key table | needed | 30 | rows.rs: 132 div lines, console-specific cells; 3 text triples |
| welcome: mod.rs | 566 | four-page welcome | oversized | 140 | `choice` (mod.rs:610-653) is `Row`; the card in `choices_page` (:433-455) is `Section`; 9 text triples; `heading`/`prose` helpers |
| welcome: model, pages, preview, window | 281 | model, texts, preview | needed | 0 | preview.rs already builds from `ListRow` |
| update: body.rs | 205 | phase views | oversized | 25 | 92 div lines, mostly column wrappers and test-selector wrappers (`button`, body.rs:58-80) |
| update: mod, words | 404 | window, words | needed | 0 | |

The five verdict totals at the top were computed from the rows: needed is all rows marked needed plus the needed share of rows with a small saving (page_view, rows/model/keys), oversized is select, banner, gadgets, general, gadget, developer, console mod, welcome mod and update body (3 987), duplicate is badge+tag, layout/mod, list_icon and install/modal (651), removable is checkbox.

## 3. Proposal

Ordered by lines saved per effort. All steps keep the public props of existing components, so no window needs a redesign. Each needs tests as the project rules say.

| # | extraction | uses it (files) | saved | effort | needs first |
|---|---|---|---|---|---|
| A | `Label` (or `Text`) in ui: id, string, a type-scale step (`text_micro` to `text_lg`), tone (primary, secondary, muted, error, accent), weight. It wraps `a11y_text::text` plus the `Metrics` token. Replaces 81 hand-built size, line height and colour triples (ui 33, settings 31, welcome 9, console 7, update 1). Bonus: the raw sizes now drift (10, 11, 12, 13, 14, 18, 24, 28 px) against 7 tokens | install/modal.rs (10), pages/gadgets.rs (10), page_view.rs, welcome/mod.rs (9), console/mod.rs and rows.rs, general.rs, update/body.rs, and ui banner, row, sidebar, hint_bar, empty_state, list_row | about 150 (window 90, ui 60) | S to M | nothing |
| B | `v_flex()` and `h_flex()` helpers (the Kit has the same pair, not re-read) | 44 window sites and 31 ui sites of `div().flex()`; 44 are `flex().flex_col()` | about 100 | S, mechanical | nothing |
| C | `SwitchRow` (Row + Switch + label click + write closure) | general.rs (4), developer.rs, gadget.rs, page_view.rs Toggle, welcome `choice` (2) | about 90 | S | `Row` as is |
| E | `PermissionList` shared by the gadget row and the install review. Takes groups, optional tags and change markers | gadgets.rs:652, install/modal.rs:286-396 | about 60 | S to M | none; marker and tag options come from the modal |
| G | `Icon` takes over `ListIcon` (`Icon::...size(36).glyph(28)` plus `pending`) | list_row.rs, launcher/mod.rs:2198-2213, welcome/preview.rs:80, gadget_view/mod.rs:443 | about 50 | S | launcher agent's files, coordinate |
| F | `HintBar` accepts a hint with several combos and a fixed-height variant | console/mod.rs:578-635 | about 50 | S | `HintItem.also` becomes a list |
| H | One `Badge` with `filled` and `described` replaces `Tag` and `Badge` | modal.rs `tag`, gadgets.rs:609 | about 50 | S | none |
| D | `SettingsPage` (title, optional description, children column) | general, developer, gadgets, gadget, routes.rs `host_page` | about 50 | S | none |
| M | Remove standalone `Checkbox` | gallery/base_controls.rs, shared_states.rs | about 90 with stories | S | Jakob's decision (section 4) |
| J | `FieldBox` frame (border, fill, radius, ring, Escape hook) shared by the Select trigger and text fields | page_view.rs:861-920, console filter_frame (:913), select.rs:560-595 | about 40 | M | Select split (K) |
| K | Split `Select` into trigger, option row and state | select.rs | about 40 with J, rest neutral | M | none. Keeps a later Kit swap local |
| I | One tab-stop primitive: `interactive` replaces `tab_stop_button`; Banner and Disclosure call it | layout/mod.rs, banner.rs, sidebar.rs, disclosure.rs | about 25 | S | none |
| Q | Drop the four div wrappers around `Banner` and use `dimmed`/`selector` | gadgets.rs:743-815 | about 25 | S | `selector` semantics (Banner appends `-action`) |
| L | `RowNote` with a fade option | page_view.rs:1015 | about 12 | S | none |

Sum 830, minus overlap (A with C, E, Q and H touch the same lines) gives 650 to 780 net. Do A, B, C first: they are the whole mechanical gain, about 300 lines, and they are what makes a window read like React markup (`SwitchRow::new(..)`, `Label::new(..).muted()`).

## 4. Does a finer split let more of GPUI Kit fit?

No, not by itself.
- Kit's replaceable rows are behaviour engines under our look: input, select, slider, scrollbar, popover, tooltip, modal (Kit report section 3, about 3 400 lines). Each needs look overrides because of our tokens (Tailwind steps, fixed line heights), our `Accessible` and our reduce-motion rule. How our own components are cut does not change that.
- Finer pieces help in one place only. A Select split into trigger, option row and state (K) lets `gpui-base` select replace the state part and nothing else. Same for TextField inside a `FieldBox`.
- The windows contain no Kit-shaped code: 17 % hand-built element code is glue that no Kit component removes. The Kit settings builder (setting/, Kit report section 4) only competes with our `PageView` (page_view.rs, 945 lines), which already is a data-driven builder.
- `v_flex`/`h_flex` (B) is the one thing worth copying from the Kit now. Not verified in the clone, taken from the Kit report's pointer to `component/src/styled.rs`.

## 5. Open questions for Jakob

1. Keep standalone `Checkbox`? It has no caller outside ui tests and gallery. Recommendation: remove (about 90 lines); re-add from git when a screen needs it.
2. Name and scope of the text component (A): one `Label` that also draws headings and page titles, or text only. Recommendation: text only, headings stay `a11y_text::heading`.
3. Do you want the type scale enforced (no raw `text_size(px(..))` in windows, checked by a test or a lint script)? Recommendation: yes after A, it stops the drift of 8 sizes against 7 tokens.

## 6. Not checked

- svg_policy.rs (874 lines) and image.rs (445): taken as needed, size not examined.
- text_field.rs, editor_state.rs, scroll/*, overlay/*: not re-read; the Kit report covers their Kit fit.
- Launcher window and `shared/gadget_view`: the sibling agent's block.
- The `Disableable`/`ChangeHandler`/`accessible` boilerplate across 12 controls (a macro could save about 40 lines): counted, not designed.
- 18 production `selectable(..)` test wrappers in windows and 70 `debug_selector` calls in ui: a test hook inside production code; not costed.
- Line savings are estimates from reading the sites, not from a trial refactor.

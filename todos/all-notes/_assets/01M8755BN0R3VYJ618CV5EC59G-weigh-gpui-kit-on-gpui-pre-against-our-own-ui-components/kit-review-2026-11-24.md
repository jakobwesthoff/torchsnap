# Kit review: GPUI Kit on gpui-pre against torchsnap-ui

Step todo 01M8755BN0R3VYJ618CV5EC59G. Kit clone c9174d9 (2026-11-25, workspace 0.11.0), our worktree 758b2672. Kit paths are relative to `crates/` of the clone, our paths to the repository. Read only; nothing was built.

## 1. Summary

- Moving to gpui-pre 0.3.14 is cheap on paper and is the real gate. Our pin is Zed 2026-10-22, 0.3.14 is Zed 2026-11-22, 416 commits later. The 2026-11-15 trial moved the pin in one commit (13 lines of Cargo.toml, 25 lines of code). One logbook conflict on stable Rust must be settled first (section 2).
- Kit would replace or underlie about 3 400 of our 14 373 library lines at most (input, select, slider, scrollbar, popover, tooltip, modal, segmented control). I estimate a net saving of 2 000 to 2 500 lines after overrides, 14 to 17 percent of the crate. It saves nothing in the windows (16 756 lines), which are composition code.
- Kit buys capabilities we lack: selectable rendered text, AT value actions on sliders, a tail-following message list, context menus, a settings-page builder.
- It costs: leaving the Zed pin for a third party's republication, a weekly exact-pin treadmill, a `Root` view in every window for dialogs and tooltips, an ungated init of 19 modules, and in the trial (Kit 0.8.1) +5 MB resident and +11.5 MB binary. Not re-measured on 0.11.
- Recommendation: do not take `gpui-component` wholesale. Run one S-sized spike on a scratch branch (gpui-pre 0.3.14 build check, `gpui-base` only memory and size, 6 render tests from section 6), then decide per component. Until then, rule stays: copy small Apache-2.0 patterns.

## 2. Pin cost

**Where we are.** Root `Cargo.toml:24-26` pins `gpui`, `gpui_platform`, `gpui_apple` to Zed rev faf8f0b6980205ca2659af174790a212ae3c416a. That is a Zed commit of 2026-10-22 08:51 UTC (GitHub). `Cargo.lock` has gpui 0.2.2, gpui_apple 0.1.0 and 20 packages from the Zed repository. No `[patch]` or `[replace]` exists in any `Cargo.toml` of the worktree (rg found none). Git sources besides Zed: zed-industries/font-kit, scap, wasm_thread and 13 packages from gfx-rs/wgpu, all transitive.

**Where gpui-pre is.** gpui-pre 0.3.14 was published 2026-11-23 and says "snapshot of zed@f126950" (crates.io). f126950 is dated 2026-11-22 20:21 UTC. GitHub compare faf8f0b...f126950: ahead 416, behind 0 (the API page was truncated, so take the count as the API's own). Gap: 31 days, 416 commits.

**Counterparts.** We name three Zed crates directly. All have a gpui-pre twin at 0.3.14:

| ours | gpui-pre |
|---|---|
| gpui | gpui-pre |
| gpui_platform | gpui-pre-platform (needs gpui-pre-macos on macOS) |
| gpui_apple (`AppleTextSystem`, used in `crates/torchsnap-ui/src/assets.rs:297,426`, `test_support/screenshot.rs:104`) | gpui-pre-apple (dependency of gpui-pre-macos) |
| gpui_macros, sum_tree, ztracing(+macro), scheduler, collections, http_client, refineable, util, shared_string (transitive) | gpui-pre-macros, -sum-tree, -ztracing(+macro), -scheduler, -collections, -http-client, -refineable, -util, -shared-string |

The headless test API we use (`HeadlessAppContext::with_platform`, `current_headless_renderer`, `screenshot.rs:104-108`) is the same one Kit's own render test uses (`kit/tests/rendering.rs:55-60`).

**What changes underneath.** `script/bump-gpui.ts` (header, lines 1-50) is how gpui-pre is made: the Kit authors rename Zed's crates, drop optional git-only dependencies, replace Zed's font-kit fork by the crates.io `zed-font-kit`, and adapt wgpu to 30.0.1 for Linux and Windows. The publish step audits that every crate is Apache-2.0 and no copyleft crate enters the graph. `CONTRIBUTING.md:19-27` says gpui-pre carries no behavioural patches. Same versions in both lockfiles: accesskit 0.24.1, core-text 21.0.0 (Kit pins `=21.0.0`, `component/Cargo.toml`), taffy 0.15.0, resvg and usvg 0.46.0, image 0.25.10, smol 2.0.2. Not verified: whether the font stack (`zed-font-kit` from crates.io against the git fork we use) renders text identically.

**Known cost of the move itself.** Trial step A (plans/gpui-kit-trial-log.md, 2026-11-15) swapped the pin for gpui-pre 0.3.10 with no Kit code: one code break (`KeyBinding::new` wants `&'static str`, six runtime-built bindings moved to `KeyBinding::load`), diff 13 lines `Cargo.toml`, 25 lines `actions.rs`, 648 lines `Cargo.lock`, clean build 68.8 s against 69.8 s, binary +47 KB. 0.3.10 was 3 days past our pin. 0.3.14 is 31 days past it, so the break count is unknown. Effort for the move alone: S to M.

**Open conflict about stable Rust.** `plans/rw-pin-raise-log.md` says every Zed commit after our pin fails on stable 1.98.1 (`Option::map_or_default`, E0658, in `gpui_macos/src/window.rs`), tested only on tip 596dfdcf32; it takes 08cbb88 (= gpui-pre 0.3.10) as failing by inference. The trial log says gpui-pre 0.3.10 built on stable 1.98.1 and ran 98 tests. The docs.rs source of gpui-pre-macos 0.3.10 and 0.3.14 both contain `.map_or_default(` in `is_maximized`, `content_size` and `MacWindow::open`. I cannot reconcile this by reading. One `cargo check` of gpui-pre =0.3.14 on `rust-toolchain.toml` 1.98.1 settles it. If it fails, the pin move needs the `[patch]` the ledger lists as option 3, or a toolchain change.

**Ongoing cost of Kit's cadence.**
- Kit ships weekly: 17 releases in 11 weeks (0.6.1 on 2026-09-09 to 0.11.0 on 2026-11-23, crates.io), 0.6.5 yanked. gpui-pre ships weekly too, on Mondays around 00:30 UTC (0.3.7 on 09-28 to 0.3.14 on 11-23, 0.3.10 after a two-week gap).
- Kit pins every `gpui-pre-*` crate with `=x.y.z` (root `Cargo.toml`, comment above the gpui entries, check in `script/check-gpui-pin.ts`) after a caret requirement once moved users onto a snapshot Kit did not compile with (issue #3156 in that comment). Our own `gpui` dependency must carry the same version. Our GPUI version is therefore whatever the Kit release we use needs. We cannot take a newer snapshot alone, and a newer Kit needs the snapshot it was cut against.
- We need not follow weekly. Pin one Kit release and bump when we need a fix, as the 2026-11-15 opinion said. The price is a multi-release jump later: `release-notes.md` lists breaking changes per release (16 entries in the 0.8.0 file alone, among them the webview crate rename, the `gpui-pre` switch, `SelectionFormat`, the resize handle and scroll bounce on by default on macOS).
- The republisher is a single party. If the Kit authors stop, gpui-pre stops (fallback: our git pin again, or a vendored GPUI).
- What we gain on the pin: our todos list GPUI gaps at the old pin (no `aria_live`, no `aria_controls` id, no element transforms; for example todos 01M7H1V5HNXEDZEBCRPK0M1RH9, 01M7ME9C455Y1K199KRNWRF8P4). A newer snapshot may close some. Not checked per item. Kit itself uses `AccessibleAction`, `accessible_name`, `aria_active_descendant` (rg in `base/src`); it uses no `aria_modal`, `aria_live` or `aria_controls`.

## 3. Pairing table

Lines are production lines from the fact pack. Effort is the cost of adopting the Kit side for that row. `building-block` means our component keeps its API and look and builds on a `gpui-base` primitive.

| our module (lines) | Kit counterpart (lines) | verdict | effort | deltas and evidence |
|---|---|---|---|---|
| a11y, a11y_text (219) | no shared builder; `accessibility_label`, `RoleOverride` per control in `base/src`, `a11y_disabled.rs` (305) | keep | | One `Accessible` struct (`a11y.rs`) for every control. Kit sets roles per component (input has 73 role/aria hits, `component/src/input/input.rs`). |
| actions, keys, roving, traits, prelude, released, lib (368) | `kbd.rs` format only (224) | keep | | Our one key vocabulary (ADR 98). Trial B3: Kit labels `⏎`, `⎋` where we show `↵`, `Esc`. |
| assets, icon (209) | `gpui-kit-assets` Lucide, ISC, 101 default icons (`assets/`); `icon.rs` (219) | keep | | We ship our own icon set and fonts. |
| svg_policy (874) | none | keep | | No counterpart. |
| image (445) | none | keep | | Decode cache on `gpui::ImageFormat`. |
| focus_ring (137) | `component/src/styled.rs:133-257` `focus_ring_style`, `Theme::focus_ring` flag | keep | | Ours has placements (outside, bordered) and ring groups. |
| theme (334) | `component/src/theme/` (2 869): 136 `Hsla` tokens, JSON themes, registry | keep | M if Kit used | Ours is the React/Tailwind palette with fixed line heights (`metrics.rs:1-8`). Any Kit use needs a mapping into Kit tokens (trial B1 did a second `Theme::update` pass). |
| motion (211) | `base/src/motion/` + `motion.rs` (2 377) | keep | | We need `Tween` and the launcher window fade only. |
| controls/button (197) | `button/button.rs` (2 182), `base/src/button.rs` (810) | keep | | Kit: 9 variants (primary to text), 5 sizes, loading, tooltip, dropdown caret. Ours: 4 variants, 2 fixed heights (32, 24 px, `button.rs:55-70`). Kit's sizes use Tailwind steps (`button.rs:709-726`). Every look rule would be an override. |
| controls/checkbox, switch, progress_bar, badge, tag (448) | `checkbox` 342, `switch` 247, `progress` 324, `badge` 139, `tag` 232; base versions 714, 745, 182 | keep | | Each is a div plus state. Kit's base carries 11 to 14 a11y hooks per control, ours the shared `Accessible`. Restyle plus audit costs about what the control costs. Ours reads the system reduce-motion (`switch.rs:21-34`). |
| controls/slider (328) | `component/src/slider.rs` (304) over `base/src/slider.rs` (1 714) | building-block | M | Kit adds AT value actions (`AccessibleAction`, `ActionData`, `base/src/slider.rs:1-10`), vertical, RTL, touch. Ours reports once on release (`slider.rs:5-9`); Kit emits `Change` while dragging and `Release` at the end, so the same rule is possible. Check keyboard steps. |
| controls/select (544) | `select.rs` (761), `combobox.rs` (917, `multiple`), `base/src/select.rs` (608) | building-block | M | Ours is stateless `RenderOnce` with keyed window state, a colour dot per option, checkbox rows in multi mode, list stays open (`select.rs:1-14`). Kit's `Select` is an entity with a delegate (`select.rs:73,127`), search, clear, empty state, menu width. Different state model, so ours stays the API. |
| controls/segmented_control (185) | `tab/tab.rs` `TabVariant::Segmented` (tab 1 686), `base/src/toggle_group.rs` (67) | keep | | Kit's tab family is much larger than the need. |
| controls/shortcut_recorder, shortcut_combo, shortcut_keys, key_cap (590) | none (Kbd displays only) | keep | | No recorder in Kit (rg). |
| controls/confirm_button, copy_button, disclosure, drop_zone, error_details, filter_pill, time_label (782) | `clipboard` 140, `collapsible` 64, `accordion` 331, `time` 1 045 | keep | | Small, product-specific behaviour (confirm timing, copy feedback, relative time with injected clock). |
| controls/interaction, mod, testing (297) | `base/src/state_style.rs`, `test_support.rs` (762) | keep | | Shared tab stop, ring, pointer cursor, disabled opacity (`interaction.rs:1-24`). |
| text/text_field, editor_state (1 455) | `gpui_base::input::Input` single line, unstyled (`base/src/input/input/mod.rs:10-16`) on a 29 911-line engine; `component/src/input/input.rs` (1 710) | building-block | M | Ours: one line, grapheme moves, IME, 100 undo steps, UTF-16 conversion (`editor_state.rs:5-25`). Trial B2 shrank the search input from 1 109 to about 240 lines but needed key re-binds under `<ctx> > Input`, a Cmd+C capture, a paste hook, a placeholder colour we could not match and `set_selected_text_range` as no-op. Kit gains: word move, double-click word select, masks, multi-line later. Re-check on 0.11. |
| text/code_view, highlight (162) | `highlighter/` (3 393), feature `syntect` or `tree-sitter` | keep | | Ours is a virtual list of lines. Kit's highlighter is off by default and heavy. |
| markdown (456) | `text/` (885) over `base/src/text/` (30 824); parses with the `markdown` crate | keep | | Ours renders the `torchsnap_markdown::Document` block model, no selection, `CopyButton` instead (`markdown/view.rs:6-8`). Kit's view has selection (`component/src/text/mod.rs:421`). Becomes `building-block` only if selectable text is wanted. |
| scroll/scrollbar, source, scroll_view (418) | `base/src/scrollbar.rs` (3 314), `scroll/` | building-block | M | Ours: 278-line overlay that follows `cx.should_auto_hide_scrollbars()` (`scrollbar.rs:188`) and reduce motion. Kit: `ScrollbarMode` Scrolling (default) / Hover / Always, 2 s idle hold, thumb 6/8 px (`base/src/scrollbar.rs:21-48`), reads `ListState`, `ScrollHandle`, `UniformListScrollHandle`, plus macOS-style bounce (`release-notes.md`). Not verified: whether Kit follows the macOS scroller style. |
| scroll/virtual_list (335) | `base/src/virtual_list.rs` (1 024, items of known size); `message_scroller.rs` (362) | keep (message_scroller as building-block for the console) | S | Ours wraps GPUI `list` and `uniform_list`, has a `TailTracker`, variable rows (`virtual_list.rs:1-12`); the console uses variable rows (`windows/console/mod.rs:92,196`). Kit's `VirtualList` needs sizes up front (`base/src/virtual_list.rs:1-12`) so it does not fit. `MessageScroller` is the same idea as ours (`FollowMode::Tail`, jump button, `message_scroller.rs:30-60,246-258`). |
| scroll/columns (336) | `table/` (3 459), `base/src/table.rs` (424) | keep | | Kit's table uses `uniform_list` with a row height from its size enum (`table/state.rs:20,860-875`). Console rows wrap and vary. We already took the column drag pattern (`columns.rs:14-17`). |
| list/list_row, item_grid, placeholder, list_icon, section_header (686) | `list/` (1 369: `ListDelegate`, sections, search), `ListItem` (304) | keep | | Ours places rows by arithmetic on fixed height classes for the paged launcher window (`list_row.rs:19-23`, `section_header.rs`). Trial B4 used only Kit's `ListItem` and overrode padding, hover and accent border. |
| overlay/popover (191) | `popover.rs` (354), `base/src/popover.rs` (754), `positioner.rs` (848) | building-block | M | Kit's popover does not use `Root` (rg). Ours picks the side from trigger bounds, ignores the trigger's own outside click (`popover.rs:1-20`). Compare placement. |
| overlay/tooltip (95) | `tooltip.rs` (360), `base/src/tooltip.rs` (609) | building-block | M | Kit renders tooltips in `Root`'s overlay (`component/src/root.rs:28-35`); needs `Root` as every window's root. Ours caps width, shows on keyboard focus (`tooltip.rs:1-10`). |
| overlay/modal, focus_trap (300) | `dialog/` (1 374), `base/src/dialog.rs` (944), `alert_dialog` (352), `focus_trap.rs` (278) | building-block | M to L | Needs `Root` (`root.rs` holds `active_dialogs`, `active_sheet`). Ours: scrim click does nothing, primary button focused, focus returns, `BehindModal` hides the rest from AT (`modal.rs:1-25`). Kit has the same Tab-walk trick (`base/src/root.rs:12-35`). |
| layout/banner (199) | `alert.rs` (217), `notification.rs` (843) | keep | | The launcher notice stays its own (ADR 98). |
| layout/card, row, row_note, section, stat_row, search_row, selectable (654) | `group_box` 152, `description_list` 295, `form` 412, `setting/item` 329 | keep | | Our `Section` is a titled card with hairlines of fixed heights (`section.rs:25-30`). Kit's `Settings` builds pages from data (`setting/settings.rs`); see render test 1. |
| layout/sidebar (366) | `sidebar/` (1 138), `setting/settings.rs` (491) | keep | | Kit's sidebar is a menu tree with header/footer/collapse. Ours is the settings card sidebar with roving focus and traffic-light room (`sidebar.rs:25-40`). |
| layout/detail_pane, split_pane, hint_bar (400) | `resizable.rs` (100), `base/src/resizable/`, `status_bar` (76) | keep | | Detail pane scrolls by half pages from outside while focus stays in the list (`detail_pane.rs:1-8`); no Kit counterpart. |
| layout/empty_state (105) | `empty.rs` (301) | keep | | Ours is one list option for AT (`empty_state.rs:1-5`). |
| layout/window_chrome (67) | `title_bar.rs` (405), `window_border.rs` (399) | keep | | Transparent title bar with native traffic lights. |
| layout/mod (51) | none | keep | | |
| loading/mod, shimmer (207) | `skeleton` 51, `shimmer` 397, `spinner` 59 | keep | | Ours shows only after `LOADING_AFTER` (`loading/mod.rs:1-8`). |
| test support (screenshot, probe; not in fact pack) | `base/src/test_support.rs` (762), `kit/tests/rendering.rs` (1 315) | keep | | Same `HeadlessAppContext` API; Kit's file is a reference for rendering Kit widgets. |
| gallery (1 888) | `story/` crate (33 593) | keep (separate step) | | Not a counterpart. |

Totals. Rows marked `building-block` cover slider 328, select 544, text 1 455, scrollbar 418, popover 191, tooltip 95, modal 300, message list part of virtual_list: about 3 400 lines. Everything else (about 11 000 lines) is `keep`. No row is plain `replace`: each Kit component needs a theme mapping, overrides for our look and a behaviour audit (trial log B2 to B4).

## 4. What Kit has that we would otherwise build later

| item (Kit lines) | plausible use | note |
|---|---|---|
| selectable rendered text (`base/src/text_selection.rs` 6 153, `selectable_text` 734, `text/window_selection.rs`) | console rows, release notes, error details | The one item Kit does at a size we will not match. Needs a decision (open question 1). |
| `message_scroller` (362) | console tail view | Same job as our `TailTracker` list; saves little. |
| `menu/` incl. context menu (2 419), `native_menu` (909, AppKit NSMenu via objc2) | console row context menu, app menu | `menu` needs `Root`? Not checked. |
| `notification` (843), `base/src/toast.rs` (1 011) | update and restart notices | We have `Banner`. |
| `tree` (113 + base 895) | gadget or catalog tree | No current screen. |
| `setting/` (1 820), `form` (412), `number_input` (537) | settings pages from data | Our settings window is 4 527 lines of mostly domain rows (fact pack in step brief). Could shrink if pages become data. Unverified. |
| `table` (3 459) | console if rows become uniform | Not fit for wrapped rows today. |
| `highlighter` (3 393) | JSON and code in console and gadget logs | Off by default, optional syntect (MIT). |
| `hover_card`, `breadcrumb`, `tab`, `pagination`, `rating`, `color_picker`, `calendar`/`date_picker`, `resizable` | gadget UI nodes or settings | Only if gadget UI (ADR 114, launcher only) grows to need them. |
| `resizable` (100 + base) | console split | |

Not plausible for this app: `chart`, `diff`, `dock`, `carousel`, `questionnaire`, `speech`, `shell`, `webview`, `command`.

## 5. Licences

Verified from the clone:
- Crates `gpui-kit`, `gpui-component`, `gpui-base`, `gpui-component-macros`, `gpui-kit-assets`, `gpui-fps`, `gpui-shell`, `gpui-webview` all say `license = "Apache-2.0"` in their `Cargo.toml` (`publish = true`). `story` and `story-web` are `publish = false` and carry no licence field; we would not depend on them. Root `LICENSE-APACHE`: Copyright 2024-2026 Longbridge.
- `crates/assets/LICENSE-LUCIDE`: Lucide icons, ISC.
- `LICENSE-DOCS.md`: CC BY 4.0 for documentation prose only, "does not apply to software source".
- gpui-pre crates: Apache-2.0 (crates.io, gpui-pre 0.3.14). `script/bump-gpui.ts` header step 5 and 6: Zed's licence and notices stay, and the audit rejects a non-Apache crate or a copyleft crate in the graph.
- The 2026-11-15 trial measured Kit 0.8.1 with `cargo metadata`: +94 / -18 packages, no GPL, LGPL or AGPL added (trial log, Licences). Added licences were MIT, Apache-2.0, 0BSD, Unlicense, BSD-3-Clause, CC0-1.0 (notify), Zlib, ISC.

Not verified (no cargo allowed, no licence data in `Cargo.lock`):
- The same check for 0.11.0. Kit `Cargo.lock` has 1 065 packages, 396 names not in ours; most belong to `gpui-shell`, `gpui-webview`, the story crates, optional tree-sitter grammars, speech and Linux. From memory only: `notify` 8.2 is CC0-1.0, `resvg`/`usvg` 0.46 are MPL-2.0 (already in our lock through gpui), `ropey` 2.0.0-beta.1, `markdown` 1.0, `similar` 2.7, `rust-i18n` 4.2, `html5ever` MIT or Apache. Confirm with `cargo metadata` on a spike branch.
- Optional features, off by default: `syntect` with `two-face` bundles Sublime syntaxes whose individual licences I did not check. `cpal` (speech) is Apache-2.0 from memory. `quickjs-jit*` (shell) licence unknown to me; the shell crate is not in the `gpui-kit` closure.
- Copying code instead of depending keeps the rule: Apache-2.0 into MPL-2.0 files needs the notice and an entry in `THIRD-PARTY-NOTICES`, as `scroll/columns.rs:14-17` already does.

## 6. Candidates for render tests

Kit's own `kit/tests/rendering.rs` is a ready pattern for a headless render of Kit widgets with `HeadlessAppContext`. Render the Kit side with our palette mapped into Kit tokens, next to ours, light and dark.

1. **Settings page**: Kit `Settings` + `SettingPage` + fields + `Sidebar` against our settings window. Most different in look (sidebar, group boxes, search, reset) and the only place a data-driven builder could cut the 4 527 window lines.
2. **Select, single and multi**: Kit `Select` and `Combobox(multiple)` against `controls/select.rs`. Complicated: popover, search, keyboard, delegate state; our colour dots and checkbox rows.
3. **Single-line input in the launcher search row**: `gpui_base::input::Input` (unstyled) against `text_field`. The trial's override list (B2) must be re-checked on 0.11; also measure RSS with `gpui-base` only, which was never tried.
4. **Scrollbar with a long list**: Kit `Scrollbar` (Scrolling and Hover modes, bounce) against ours, with `ListState` and `ScrollHandle`. Visually and behaviourally different (thumb size, fade, hover grow).
5. **Tail list with variable rows**: `MessageScroller` against our `VirtualList::variable` with a jump pill, 10 000 wrapped rows. Decides the console list.
6. **Modal through `Root`**: Kit `Dialog` against `overlay/modal.rs` for the install review. Shows the `Root` wrapping cost, focus return and AT behaviour.

Slider (AT actions) is the seventh and cheapest; add it if the spike has time.

## 7. Proposal

1. Spike, S, scratch worktree, nothing merged: on `rust-toolchain.toml` 1.98.1 run `cargo check` with gpui-pre =0.3.14 and the three platform crates. Settles the stable-Rust conflict (section 2). Needs: a free build slot.
2. If it builds: count API breaks against our 4 weeks of Zed history and record them. Decide the pin move on its own merit, without Kit. Gain: newer GPUI, crates.io-only dependency, a headless test API unchanged.
3. Only then add `gpui-base` (not `gpui-component`) to the spike and measure: resident memory, binary size, clean build time, against trial numbers (+5 MB, +11.5 MB, +16 s at 0.8.1).
4. Run render tests 1 to 6. Jakob looks at the images and decides per component.
5. Adopt in this order if wanted: scrollbar, slider, select, input (each behind our own API, so no window changes), then overlays with `Root`.
6. Keep the rule "copy small Apache-2.0 patterns with attribution" for anything not adopted.

## 8. Open questions for Jakob

- Is selectable rendered text wanted (console rows, release notes, error details)? Recommendation: decide before the spike; it is the one gain we cannot build cheaply. If no, the case for Kit shrinks to about 2 000 lines of savings.
- Are you willing to follow a third party's republication (gpui-pre) instead of Zed's git, with a possible fallback to the git pin? Recommendation: yes only if step 1 builds on stable and the spike shows no regression, because it also unlocks newer GPUI independent of Kit.
- Is a launcher memory and size tax acceptable? Recommendation: only if the `gpui-base`-only measurement is under about 1 MB; the trial's +5 MB (19 percent of idle) is not worth 900 saved lines.

## 9. Not checked

- No build, so: whether gpui-pre 0.3.14 compiles on 1.98.1, the real number of API breaks, memory and binary size of Kit 0.11, licences of the 0.11 closure.
- Visual and behavioural deltas are read from code only; no component was rendered.
- Whether Kit's scrollbar follows the macOS scroller style and whether Kit's `menu` needs `Root`.
- VoiceOver quality of Kit's controls (untested in the trial too).
- The windows' own code (launcher 5 950, settings 4 527, console 1 885) was not read; Kit's effect on them rests on the settings builder alone.
- Kit's sizes are lines of production code from the fact pack, not compiled size.

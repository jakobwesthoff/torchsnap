# Windows review: state and repeated patterns

Step todo 01M8755VZ3A4HH7TKYNN7JTA7V. Code at 758b2672. Read-only. Line numbers are repo-relative paths in that commit. Savings are estimates, not measurements.

## 1. Summary

- The windows are not large mainly because of repetition. Of the 21 140 lines in `windows` plus `shared`, 3 370 (16 %) are screenshot tests that the fact pack counts as production. `shared/gadget_view` (3 384) and `launcher_parts` serve the launcher only, so the launcher is really about 11 000 lines, half of the total.
- Repeated patterns exist and are worth extracting, but they add up to about 1 450 lines (7 %), of which about 640 are test code. Production saving is about 800 lines.
- The one large production saving is making General and Developer settings pages declarative like the host pages (about 350 lines, M). It needs two or three gaps in the page model closed first.
- State: only the launcher keeps state that a model should own (`Launcher` 39 fields, `OpenedView` 41 fields). Moving it saves no lines, but makes the gadget-view session testable without a window. L.
- Update and welcome are mostly justified. Update is 265 + 205 lines of real code; welcome's `mod.rs` is raw div chains per page and would shrink by about 40 % on shared components. Lean targets: update about 450 production lines, welcome about 500.
- Recommendation: do the screenshot helper (S), the window shell and small helpers (S each), the notice merge (S to M), then the declarative General and Developer pages (M). Leave the launcher state move until the sizing fixes of the layout report are done, as both touch `mod.rs` and `view.rs`.

## 2. Where the lines go (rough shares, read from file structure)

Shares come from the function spans of the largest files, not from every line. Rendering means element trees. State means fields and their updates. Glue means models, ports, services, window spec, init, snapshot. Sizing means layout constants and arithmetic (see the layout report). "Test code" is `screenshots.rs`.

| window | lines | rendering | state and updates | events and keys | glue | sizing | test code (screenshots) |
|---|---|---|---|---|---|---|---|
| console | 2263 | 35 % | 26 % | 12 % | 5 % | 6 % | 17 % (378) |
| launcher | 7678 | 9 % | 43 % | 7 % | 16 % | 4 % | 22 % (1723) |
| settings | 5123 | 45 % | 22 % | 2 % | 14 % | 3 % | 12 % (593) |
| update | 719 | 36 % | 6 % | 11 % | 14 % + 20 % text rules | 2 % | 15 % (108) |
| welcome | 974 | 53 % | 16 % | 2 % | 17 % | 2 % | 13 % (125) |
| shared | 4383 | mostly rendering of the gadget view surface | | | | | 10 % (443) |

Evidence per window:

- Console: `rows.rs` (531) is almost all rendering. `mod.rs` (844) holds the render at `console/mod.rs:660-910`, copy feedback state at `:377-437`, column measuring at `:935-1000`. `model.rs` (335) is the state and already an entity (`:107`). `keys.rs` (175) is the key table.
- Launcher: `mod.rs` (1853) is rendering about 35 % (`:1549-1790`, `:1875-2220`), search, selection and run about 30 % (`:807-1235`), notices state about 8 % (`:1270-1375`), sizing about 7 % (`:105-125`, `:1386-1500`), icons loading about 7 % (`:2222-2342`). `view.rs` (1605) is nearly all state machine and port glue of the gadget view session. `view_stops.rs` (552), `view_stack.rs` (341), `results.rs`, `escape.rs`, `confirm.rs` are state and keys. `screenshots.rs` (1723) is a fifth of the area.
- Settings: `page_view.rs` (916) is about half state (`:128-605`, drafts, stats, action messages) and half rendering (`:605-1108`). `gadgets.rs` (700) is rendering with a derived row model (`:73-245`). `general.rs` (450) and `developer.rs` (207) are hand-built rows. Install modal, review and bars (661) are a self-contained flow.
- Update: `mod.rs` 265 (window spec `:242-296`, bindings and actions `:49-70`, `Services` and init `:72-96`, notes cache `:98-186`, choose, close, press `:188-228`, render `:298-338`), `body.rs` 205 (rendering), `words.rs` 141 (pure text per phase), `screenshots.rs` 108.
- Welcome: `mod.rs` 568 of which about 440 is rendering of four pages plus helpers (`:259-691`). `model.rs` 113 is the page state. `window.rs` 52 is the window spec. `screenshots.rs` 125.

Cross-reference to layout violations: V6, V10 (launcher card room, `launcher/mod.rs:1454-1464`, `:2008-2015`), V17 (console hint strip, `console/mod.rs:118-119`), V18 (welcome mascot offset, `welcome/preview.rs:88`). Sizing is small in lines in every window. It is not a size problem, only a design-rule problem.

## 3. Inventory: patterns and windows

Lines saved are estimates. Effort S under a day, M days, L a week or more.

| item | verdict | saved | effort | crate | evidence | note |
|---|---|---|---|---|---|---|
| P1 Screenshot harness: light and dark test pairs, `references()`, `check()` | extract | 550 to 650 (test code) | S | torchsnap-ui `test_support::screenshot` | launcher `screenshots.rs:1076-1097`, `:1380-1400` (56 `_light`/`_dark` fns), console 7, `fn references` in 6 files, `fn check` in update, welcome, settings, shared | One `check_both(name, |appearance| image)` or a macro. The `Scene` struct with `setup`, `build`, `drive`, `view: PhantomData` is repeated in 20+ places and could take defaults. |
| P2 Window shell: `WindowSpec` impl, `Focusable`, bindings, `window_root().key_context().track_focus()`, FocusNext/FocusPrev listeners, `keep_focus`, init | extract | 100 to 150 | S to M | app `shell` (not torchsnap-ui: it uses `WindowSpec`) | `update/mod.rs:49-96,242-338`, `welcome/window.rs:1-69`, `settings/mod.rs:69-76,281-295`, `console/mod.rs:440-502,816`, `launcher/window.rs` | `options()` of update and console are the same titlebar, centred bounds, min size. Launcher stays special (pop-up). A `plain_window_options(title, size, min)` and an `on_focus_actions(root, cx)` cover four windows. |
| P3 Switch row bound to a settings key | extract | 60 to 120 | S | app `shared` | `general.rs:225-300` (login, dock, confirm destructive, three near-identical 18-line blocks), `developer.rs flag_row`, `welcome/mod.rs:610-651` `choice()`, `PageView` toggle | A `setting_switch::<K>(settings, id, label, description)` returns a `Row`. Mostly vanishes if P4 is done for General and Developer. Welcome `choice()` is the same as `layout::Row` with a switch. |
| P4 General and Developer pages as declarative `SettingsPage` | extract | 300 to 400 | M | app `windows/settings/pages` over `PageView` | `host_pages.rs` already does Appearance, Frecency, Website Metadata this way. `Item` has Toggle, Choice, Shortcut, Stats, Action, Note (`gadgets/gadget-manifest/src/page.rs:52-84`) | Gaps to close first: a toggle backed by `LoginItemModel` (page source value and set), an Escape row whose description follows the chosen value, a read-only path line with an Open action. Emblem and About stay hand-built. Check that host-only items do not leak into the gadget manifest format (ADR needed? not checked). |
| P5 Notice and banner: `Banner` vs `LauncherNotice`, and the save failure shown twice | extract | 100 to 130 | S to M | ui `layout/banner.rs` as the one component; `models/settings.rs` for a `SaveNotice` view model | `banner.rs:38-60` (468 lines) vs `shared/launcher_parts/launcher_notice.rs:21-135`; launcher `mod.rs:1344-1358,1752-1787`; settings `mod.rs:241-280` | Same fields: message, action, dismiss, announcement count, id prefix. The wording and the retry rule of the save failure sit in two windows. The launcher notice has its own look (one line, cut text), so the merge is a style, not a copy. |
| P6 Services and test-seam globals per window or page | simplify | 60 | S | app `windows/settings`, `shell` | `general.rs:135-172`, `developer.rs:60-100` (`Wiring`, `install_host`), `update/mod.rs:72-96`, `console/mod.rs:131-140` | Each page builds its own `Services` from `AppState`. Build once in `Settings::new` and pass down. Update's `Services` global exists only so tests can pass an opener (`init_with`). |
| P7 Timed feedback ("Copied", notes, "show for N ms then hide") | extract | 100 | S | torchsnap-ui | console `mod.rs:377-437`, `copy_button.rs:28,93-104`, launcher `mod.rs:375` (`note_timer`), `mascot_info_overlay.rs:73-93`, `page_view.rs:505` | Console hand-rolls what `CopyButton` does (same 1500 ms). A small `Flash` value with replace-cancels-timer would serve all five. Why console does not use `CopyButton` is unknown (it copies text computed on click). |
| P8 Text styles: `text_size(px(N))` plus `text_color(palette.text_*)` | simplify | 60 | S | torchsnap-ui `theme` | text_size 58 sites (settings 31, welcome 10, console 8, update 5, shared 4), secondary colour 39 sites | A type scale (title, heading, body, caption). The gain is consistency and one place for the sizing rule, not lines. Heading helpers (`welcome/mod.rs:582`, `settings/routes.rs:41`, `update/body.rs:150`) fall into it. |
| P9 Login item wording and read | simplify | 25 | S | app `models/login_item.rs` | `welcome/model.rs:97-110` vs `general.rs:225-250` | `launch_at_login`, `login_error` and `login_error_line` appear in both with different error wording. Put the read and the sentence on `LoginItemModel`. Whether the wording must differ is unknown. |
| P10 `install_fixture` and `AppState` setup in screenshots | extract | 40 (test) | S | app `test_support` | `welcome/screenshots.rs:46-75`, `settings/screenshots.rs:181-200` | Same models and fake platform. |
| P11 `snapshot`, `render`, `new`, `row`, `select`, `clear` etc. | keep | 0 | | | fact pack names | Same names, different bodies. `snapshot` is each window's control-protocol JSON (20 to 60 lines each) and has no shared shape. |
| console | simplify | 50 | S | | `console/mod.rs:377-437` | Fold copy feedback into P7. State is already in `ConsoleModel`. |
| launcher | simplify | 0 now, structure later | L | | `mod.rs:317-415`, `view.rs:201-292`, `session.rs:16` | See section 4. |
| settings | simplify | 400 to 500 with P3 to P6 | M | | see P3, P4, P6 | `PageView` (9 fields) is fine: its tests run headless (`page_view/tests.rs`). |
| update | keep, trim | 40 | S | | section 5 | Window owns no update state except the notes cache. |
| welcome | simplify | 200 to 250 | M | | section 5 | Pages as data, shared Row and Section. |
| shared/gadget_view | keep | 0 | | | used by launcher only (rg) | It is launcher code under `shared`. Moving it under `windows/launcher` states the truth. Not read in depth. |

## 4. State a model should own

- Launcher, view session (`OpenedView`, `view.rs:201-292`, 41 fields). It holds the last good tree, outstanding queries, window asks for long lists, selection and its dwell rules, three timers (stand-in, selection rest, busy), a speech announcer and the scrollbar. The module doc (`view.rs:1-9`) says the session lives in the host and the launcher keeps what it shows of it. In practice `view.rs` is 1 600 lines of state machine and port glue inside `impl Launcher`. A `ViewSessionModel` entity would own the state machine, publish "tree changed", "footer line", "closed" as events, and leave `Launcher` the rendering and the key routing. Gain: tests without a window (`view_tests.rs` now needs the window), fewer fields in `Launcher`. Cost: L, as the model needs gadget effects and confirmation hooks. No line saving.
- Launcher, notices (`mod.rs:1235-1375`, `render_notice` `:1699-1790`). Recovery, save failure and failed-gadget notices each have a refresh method that reads a model, compares with the shown value and notifies. `LauncherSession` already stores the dismissed flags (`session.rs`). A `NoticesModel` (or a method on `LauncherSession`) that yields the one notice to show removes 3 fields and about 110 lines of refresh code. M.
- Launcher, `session.rs:16` already says "TODO: a window-scoped `LauncherModel` (F6)". This is the maintainer's own open item and the two points above are its content.
- Launcher, sizing state (`card_room`, `inline_measure`, `mod.rs:1386-1500`). Do not move it into a model. The layout report (V6, V10) removes most of it.
- Update (`notes`, `notes_for`, `notes_text`, `update/mod.rs:104-186`). Parsing release notes is not window state. `UpdateModel` (or core's `Available`) should hold parsed sections, so the doc claim "the window owns no update state" (`:5-8`) becomes true. S, saves about 30 lines in the window.
- Console. State is already a model. The five copy fields are P7.
- Welcome. `WelcomeModel` holds the page and answers. The window keeps four `FocusHandle`s and the page-change logic in an observe closure (`welcome/mod.rs:147-162`). That is window work (focus) and stays.
- Settings. `Settings` has 7 fields. `PageView` (9 fields, `page_view.rs:128`) mixes drafts, stats and action messages with rendering but is covered headless. `GadgetRow` (`gadgets.rs:73`) is a derived view model with unit tests. Keep.

## 5. Update and welcome

Update, 719 lines:

- Real code: 470 (`mod.rs` 265, `body.rs` 205). `words.rs` (141) is pure text per phase with its own tests. `screenshots.rs` (108) is test code. So 33 % of the figure is not the window.
- Why 265 in `mod.rs`: window spec 55, bindings and `Services` 45, notes parsing 45, choose, close and primary-key rules 55, snapshot 20, render 40. The rest is imports and docs.
- Why 205 in `body.rs`: each phase builds its tree by hand, with `debug_selector` and `Accessible` wrappers per element (`body.rs:26-32,85-90`), inline sizes (`text_size(px(18.))`, `px(13.)`, `px(12.)`) and `ProgressBar` per phase. The notes view (`:156-233`) is 80 lines.
- Lean version: P2 (window shell) saves about 40, notes cache into the model about 30, P8 text styles about 15. About 450 production lines. A phase-to-view description (title, subtitle, bar, buttons) is already what `words.rs` is, so there is no further gain from a new abstraction.

Welcome, 974 lines:

- Real code: 568 + 113 + 58 + 58 + 52 = 849. Screenshots 125.
- Why `mod.rs` is 568: four pages each built as a chain of divs with their own margins (`mt(px(8.))`, `mt(px(16.))`, `mt(px(20.))`, `mt(px(12.))`, `mt(px(24.))`) and text styles (`welcome/mod.rs:367-577`). The switch row `choice()` (`:610-651`) repeats settings `Row`. Dots, page status, back button, fade, heading and prose helpers add 150 more. The constructor wires models and focus for 80 lines (`:107-185`).
- Lean version: pages as data (heading, paragraphs, kind) drawn by one function with a vertical stack and gap tokens; the Choices page on `layout::Section` and `Row` (needs the card look of `surface_group`); P2 and P3 shared. `mod.rs` falls from 568 to about 300 and the area from 974 to about 650 including screenshots. Cost M. Risk: the fade, focus and announcement rules are tested (`welcome/tests.rs`, 1 145 lines), so the tests protect a rewrite.
- Why the reason for hand-built rows is unknown: the `Row` component may not have been available when the welcome was written. Not checked in the history.

## 6. Proposal, in order

1. P1 screenshot helper in `torchsnap-ui::test_support` and P10. Needs nothing. S. Saves the most lines for the least risk and shrinks every later diff.
2. P7 `Flash` and console copy feedback, P9, P6. Each S, independent.
3. P2 window shell helpers, then apply to update and welcome first. Needs nothing. S to M.
4. P5 merge `LauncherNotice` into `Banner` and add a `SaveNotice` view model. Needs the launcher's notice look decided (one line, cut text). S to M.
5. P4 declarative General and Developer pages, with P3 as the fallback if the gaps in the page model are too costly. Needs the three gaps closed in `PageView` and a decision on host-only items. M.
6. Welcome on shared components (after 3 and 5). M.
7. Launcher notices model and the `ViewSessionModel` (F6). After the layout chain fixes (V6, V10) touch `mod.rs`, to avoid double work. L.
8. Move `shared/gadget_view` and the launcher-only parts of `launcher_parts` under `windows/launcher`. Mechanical, S, only to make the numbers honest.

## 7. Open questions for Jakob

- Should visual-test code count in the size figure? Recommendation: report production and test lines apart. The 21 140 drops to 17 770 and the windows (13 830 without screenshots) are close to the library's 14 400, which changes the picture.
- May host-only items (login toggle, dynamic description) join the settings page model? Recommendation: add them to the host side only (`HostSource`), not to the gadget manifest format, so gadget authors see no change.
- Is the launcher state move (F6) worth an L now? Recommendation: after the layout chains, as it saves no lines and the gain is test speed and review size.

## 8. Not checked

- `shared/gadget_view` (3 384 lines) and its overlap with `gadget-ui` (8 739) and the gallery fixtures. The launcher screenshot fixtures (`launcher/screenshots.rs:182-740`, about 560 lines of view trees) may repeat gallery fixtures. Not compared.
- `settings/install/*` (661), `gadget.rs` page, `emblem.rs` (250), `mascot_*` files, `view_stops.rs` beyond its head: not read.
- The line shares in section 2 are structural estimates. A scripted per-function classification was tried and dropped as unreliable.
- Whether the declarative pages (P4) cost startup time or memory: not measured.
- Git history of why welcome and console do not use `Row` and `CopyButton`: not read.

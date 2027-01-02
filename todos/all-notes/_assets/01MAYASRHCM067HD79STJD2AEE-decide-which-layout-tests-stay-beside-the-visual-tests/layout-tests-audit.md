# Layout tests vs. visual tests: audit

Commit 627ba23d7. Read-only: no build or test was run.

## Summary

Candidates: 952 tests (16929 lines) in `torchsnap-ui` and `torchsnap-app` test files that measure bounds, paint or presence. Many only use bounds to find a click target; those are in D.

| Class | Meaning | torchsnap-ui | torchsnap-app | Total | Lines |
|---|---|---|---|---|---|
| A | a named picture already fails for the same mistake | 56 | 63 | 119 | 1835 |
| B | layout only, no picture of that state | 108 | 91 | 199 | 3379 |
| C | partly pictured | 10 | 42 | 52 | 1159 |
| D | a picture cannot replace it | 294 | 288 | 582 | 10556 |

Class A in numbers:

- 119 tests, 1835 lines, plus 40 lines of three helpers only they use (`assert_notes_below`, `grouped`, `draws_the_restore_arrows`).
- Share of run time: 1.67 s of 321.8 s summed test time (0.5 %) in a full run (10128 tests; the 240 picture tests take 99.6 s of it). This is CPU time summed over parallel tests, not wall time.
- A is 11 % of the candidate lines: most layout-looking tests also check behaviour or a state no picture shows.
- The suspicion holds for about one in eight candidates. B is the larger group (199), and deleting it would lose coverage unless pictures are added first.

How sure: each test was read in a compacted form and judged by hand. Reference PNGs (Linux, light) of about 80 distinct pictures were opened and the elements the A rows rely on were visible; not every A row was compared against its picture individually, and macOS references were not opened. Where in doubt a test went to B, C or D.

## Count per file

| File | A | B | C | D | A lines |
|---|---|---|---|---|---|
| torchsnap-app/src/windows/launcher/components/launcher_footer_tests.rs | 0 | 2 | 0 | 1 | 0 |
| torchsnap-app/src/windows/launcher/components/launcher_notice_tests.rs | 3 | 0 | 0 | 0 | 30 |
| torchsnap-app/src/components/shortcut_section_tests.rs | 0 | 2 | 1 | 5 | 0 |
| torchsnap-app/src/windows/console/view_tests.rs | 21 | 16 | 2 | 68 | 443 |
| torchsnap-app/src/windows/launcher/inline_tests.rs | 4 | 6 | 0 | 10 | 65 |
| torchsnap-app/src/windows/launcher/components/inline_view_tests.rs | 0 | 0 | 1 | 0 | 0 |
| torchsnap-app/src/windows/launcher/row_confirm_tests.rs | 1 | 0 | 0 | 3 | 16 |
| torchsnap-app/src/windows/launcher/view_tests.rs | 4 | 4 | 6 | 30 | 65 |
| torchsnap-app/src/windows/launcher/gadget_view/view_session_tests/confirm_tests.rs | 0 | 0 | 2 | 1 | 0 |
| torchsnap-app/src/windows/launcher/gadget_view/view_session_tests/layout_tests.rs | 0 | 2 | 1 | 1 | 0 |
| torchsnap-app/src/windows/launcher/gadget_view/view_session_tests/overlay_tests.rs | 0 | 1 | 0 | 7 | 0 |
| torchsnap-app/src/windows/launcher/gadget_view/view_session_tests/pictures_tests.rs | 0 | 2 | 0 | 4 | 0 |
| torchsnap-app/src/windows/launcher/gadget_view/view_session_tests/scrolling_tests.rs | 2 | 2 | 0 | 8 | 24 |
| torchsnap-app/src/windows/launcher/gadget_view/view_session_tests/session_tests.rs | 0 | 0 | 1 | 5 | 0 |
| torchsnap-app/src/windows/settings/install/tests.rs | 2 | 4 | 3 | 5 | 10 |
| torchsnap-app/src/windows/settings/page_view/tests.rs | 2 | 4 | 3 | 7 | 38 |
| torchsnap-app/src/windows/settings/page_view/view_item_tests.rs | 2 | 1 | 1 | 6 | 41 |
| torchsnap-app/src/windows/settings/pages/developer_tests.rs | 0 | 1 | 1 | 1 | 0 |
| torchsnap-app/src/windows/settings/components/emblem/tests.rs | 1 | 1 | 0 | 11 | 6 |
| torchsnap-app/src/windows/settings/pages/gadget_tests.rs | 2 | 2 | 1 | 3 | 15 |
| torchsnap-app/src/windows/settings/pages/gadgets_tests.rs | 1 | 11 | 2 | 14 | 17 |
| torchsnap-app/src/windows/settings/pages/general_tests.rs | 6 | 5 | 1 | 4 | 73 |
| torchsnap-app/src/windows/settings/routes_tests.rs | 1 | 2 | 0 | 1 | 7 |
| torchsnap-app/src/windows/settings/view_tests.rs | 3 | 11 | 7 | 14 | 31 |
| torchsnap-app/src/windows/update/view_tests.rs | 3 | 3 | 5 | 15 | 32 |
| torchsnap-app/src/windows/welcome/view_tests.rs | 5 | 9 | 4 | 16 | 51 |
| torchsnap-ui/src/controls/button_tests.rs | 2 | 2 | 0 | 4 | 31 |
| torchsnap-ui/src/controls/confirm_button_tests.rs | 0 | 0 | 1 | 8 | 0 |
| torchsnap-ui/src/controls/copy_button_tests.rs | 0 | 2 | 0 | 8 | 0 |
| torchsnap-ui/src/controls/disclosure_tests.rs | 0 | 1 | 0 | 3 | 0 |
| torchsnap-ui/src/controls/error_details_tests.rs | 2 | 0 | 0 | 0 | 30 |
| torchsnap-ui/src/controls/field_frame_tests.rs | 2 | 3 | 0 | 4 | 29 |
| torchsnap-ui/src/controls/filter_pill_tests.rs | 0 | 0 | 2 | 0 | 0 |
| torchsnap-ui/src/controls/interaction_tests.rs | 0 | 1 | 0 | 0 | 0 |
| torchsnap-ui/src/controls/progress_bar_tests.rs | 2 | 0 | 0 | 8 | 26 |
| torchsnap-ui/src/controls/select_tests.rs | 4 | 5 | 0 | 19 | 61 |
| torchsnap-ui/src/controls/shortcut_recorder_tests.rs | 1 | 0 | 0 | 0 | 7 |
| torchsnap-ui/src/controls/slider_tests.rs | 2 | 0 | 1 | 9 | 19 |
| torchsnap-ui/src/controls/switch_tests.rs | 2 | 0 | 0 | 4 | 23 |
| torchsnap-ui/src/layout/banner_tests.rs | 1 | 1 | 0 | 2 | 8 |
| torchsnap-ui/src/layout/card_tests.rs | 0 | 0 | 1 | 0 | 0 |
| torchsnap-ui/src/layout/hint_bar_tests.rs | 1 | 9 | 1 | 16 | 7 |
| torchsnap-ui/src/layout/row_note_tests.rs | 1 | 0 | 0 | 0 | 11 |
| torchsnap-ui/src/layout/row_tests.rs | 2 | 0 | 0 | 3 | 71 |
| torchsnap-ui/src/layout/search_row_tests.rs | 0 | 1 | 0 | 0 | 0 |
| torchsnap-ui/src/layout/section_tests.rs | 3 | 0 | 0 | 0 | 57 |
| torchsnap-ui/src/layout/sidebar_tests.rs | 5 | 2 | 0 | 17 | 116 |
| torchsnap-ui/src/layout/window_chrome/client_frame_tests.rs | 0 | 1 | 2 | 0 | 0 |
| torchsnap-ui/src/layout/window_chrome/tests.rs | 5 | 1 | 0 | 7 | 93 |
| torchsnap-ui/src/layout/window_chrome/window_buttons_tests.rs | 1 | 0 | 0 | 0 | 7 |
| torchsnap-ui/src/markdown/view_tests.rs | 1 | 2 | 0 | 0 | 13 |
| torchsnap-ui/src/overlay/modal_tests.rs | 2 | 1 | 0 | 4 | 19 |
| torchsnap-ui/src/overlay/popover_tests.rs | 1 | 12 | 0 | 18 | 12 |
| torchsnap-ui/src/overlay/tooltip_tests.rs | 0 | 2 | 0 | 4 | 0 |
| torchsnap-ui/src/primitive/corner_tests.rs | 0 | 4 | 0 | 1 | 0 |
| torchsnap-ui/src/primitive/facts_tests.rs | 1 | 1 | 0 | 0 | 24 |
| torchsnap-ui/src/primitive/sizing_tests.rs | 0 | 9 | 0 | 0 | 0 |
| torchsnap-ui/src/primitive/tests.rs | 5 | 30 | 2 | 58 | 105 |
| torchsnap-ui/src/scroll/columns_tests.rs | 2 | 3 | 0 | 4 | 21 |
| torchsnap-ui/src/scroll/scroll_view_tests.rs | 3 | 12 | 0 | 14 | 24 |
| torchsnap-ui/src/scroll/virtual_list_tests.rs | 0 | 3 | 0 | 0 | 0 |
| torchsnap-ui/tests/visual/stories/modal_tests.rs | 1 | 0 | 0 | 0 | 9 |
| torchsnap-ui/tests/visual/stories/select_tests.rs | 1 | 0 | 0 | 0 | 21 |
| torchsnap-ui/tests/visual/stories/shortcut_recorder_tests.rs | 2 | 0 | 0 | 0 | 15 |
| torchsnap-ui/tests/visual/stories/tests.rs | 1 | 0 | 0 | 0 | 12 |

Files with class D only are left out.

## How the visual comparison works

- Every story and window test compares with `Tolerance::EXACT` (channel difference 0, differing pixel fraction 0), in `crates/torchsnap-ui/src/test_support/screenshot.rs`. A different image size fails. A missing reference fails.
- A row swap, a shift of 1, 4 or 10 px or a missing row therefore fails, because it changes pixels. What passes is a change that paints the same pixels: two identical rows swapped, or an invisible element moved or removed (hit area, resize grip, debug selector).
- Pictures are drawn at scale factor 2. Linux draws with lavapipe (`tools/nextest`), with its references in `tests/references/linux/`; macOS references are in `tests/references/`.
- The UI stories also fail on a reference no story uses. The window tests have no such check.
- `just test` (and so `just fullcycle`) runs the picture tests. `just test-visual` runs only them.
- CI runs on a public repository only. The Ubuntu job `visual` runs `just test-visual`. The macOS job `fullcycle` sets `NEXTEST_PROFILE=without-screenshots`.

## Downsides of deleting class A

- macOS CI (`fullcycle` job) runs `NEXTEST_PROFILE=without-screenshots`, so it would check none of the A properties. The CI `visual` job runs on Ubuntu only. macOS references are checked only by a local run on a Mac.
- The CI workflow runs only when the repository is public.
- A picture failure says "pixels differ" and gives a diff image. A unit test names the broken rule ("source title starts where source names start").
- `just test-visual-update` accepts whatever renders. After an intended change that re-records many pictures, an unintended move inside one of them passes unless somebody sees it in the PNG. The unit test keeps the intent.
- Stories are slow and memory hungry (about 2.9 GB peak per story run, two at a time), so the quick edit loop usually runs unit tests only.
- Unit tests use the made-up glyph metrics of the test text system, pictures use the real one. They do not measure identical geometry; for text-dependent properties the picture is the more faithful check.

## Class A: covered by a picture

Picture names are reference stems: `-light.png` / `-dark.png` in `crates/*/tests/references/linux/`.

| Test (file:line) | Asserts | Picture |
|---|---|---|
| `torchsnap-app/windows/launcher/components/launcher_notice_tests.rs:12` `the_notice_has_its_fixed_height` | notice has its fixed height | launcher-startup-notice |
| `torchsnap-app/windows/launcher/components/launcher_notice_tests.rs:20` `a_busy_notice_has_its_fixed_height_too` | busy notice has the fixed height | launcher-save-retrying |
| `torchsnap-app/windows/launcher/components/launcher_notice_tests.rs:56` `the_notice_paints_no_border_of_its_own` | notice paints no border | launcher-startup-notice |
| `torchsnap-app/windows/console/view_tests.rs:512` `the_filter_and_the_source_select_are_as_high_as_a_small_button` | filter and source select as high as a small button, same top, one gap apart | console |
| `torchsnap-app/windows/console/view_tests.rs:533` `the_filter_fills_the_second_row_up_to_the_counter` | filter runs to the counter; with operation chip it shrinks, chip between | console, console-narrowed-light |
| `torchsnap-app/windows/console/view_tests.rs:1580` `each_level_pill_is_drawn_in_its_levels_colour` | each level pill dot in its level colour, faded when off | console |
| `torchsnap-app/windows/console/view_tests.rs:1716` `the_source_title_starts_where_the_source_names_of_the_rows_start` | source title starts where source names start | console |
| `torchsnap-app/windows/console/view_tests.rs:1741` `every_source_cell_starts_with_a_dot_before_the_name` | every source cell: square dot at the left edge, before the name | console |
| `torchsnap-app/windows/console/view_tests.rs:1817` `a_hairline_runs_along_the_bottom_of_every_row_without_changing_its_height` | 1 px hairline at each row bottom, row height 24 | console |
| `torchsnap-app/windows/console/view_tests.rs:1848` `the_cells_of_every_row_line_up` | time/level/source cells of two rows line up | console |
| `torchsnap-app/windows/console/view_tests.rs:1872` `the_time_column_is_as_wide_as_the_widest_clock_measures` | time column as wide as the widest clock (mono font) | console |
| `torchsnap-app/windows/console/view_tests.rs:1900` `showing_the_copy_button_does_not_change_the_height_of_the_row` | selected row with copy button keeps one-line height | console-midnight |
| `torchsnap-app/windows/console/view_tests.rs:1993` `the_copy_slot_never_overlaps_the_fields` | copy slot ends above the field line | console-narrowed-light |
| `torchsnap-app/windows/console/view_tests.rs:2030` `a_long_message_wraps_inside_its_column_and_the_operation_stays_on_its_line` | long message wraps, operation stays on first line | console-narrowed-light |
| `torchsnap-app/windows/console/view_tests.rs:2050` `the_copy_action_is_an_icon_in_a_slot_after_the_message` | copy is a square icon button in a slot right of message and operation | console-narrowed-light |
| `torchsnap-app/windows/console/view_tests.rs:2129` `the_header_handle_sits_in_the_gap_after_the_source_cells_of_the_rows` | column handle line sits mid-gap after the source cells | console-narrowed-light |
| `torchsnap-app/windows/console/view_tests.rs:2507` `a_row_with_details_shows_one_chip_per_detail_and_a_plain_row_none` | one chip per detail, chip line without fields, none on a plain row | console-details |
| `torchsnap-app/windows/console/view_tests.rs:2757` `a_divider_shows_where_the_day_changes` | date divider only where the day changes, between the two rows | console-midnight |
| `torchsnap-app/windows/console/view_tests.rs:2785` `the_divider_band_spans_the_width_of_the_record_rows` | divider band as wide as the rows | console-midnight |
| `torchsnap-app/windows/console/view_tests.rs:3250` `the_threads_end_the_line_of_fields_each_as_an_item_of_its_own` | threads follow the last field, in order, one line high | console-threads |
| `torchsnap-app/windows/console/view_tests.rs:3268` `the_threads_come_after_a_short_field_on_the_same_line` | thread on the same line after a short field | console-threads |
| `torchsnap-app/windows/console/view_tests.rs:3280` `a_record_with_no_field_shows_only_its_thread_items_on_the_line` | record without fields: thread starts the line | console-threads |
| `torchsnap-app/windows/console/view_tests.rs:3289` `every_thread_item_has_a_link_icon_before_its_text` | link icon leads each thread item | console-threads |
| `torchsnap-app/windows/console/view_tests.rs:3302` `a_record_with_threads_and_no_field_still_draws_its_line_and_one_without_draws_none` | field/thread line drawn only when there is something | console-threads, console-midnight |
| `torchsnap-app/windows/launcher/inline_tests.rs:833` `rows_that_fit_show_no_scrollbar` | rows that fit draw no scrollbar | launcher-inline |
| `torchsnap-app/windows/launcher/inline_tests.rs:1311` `a_tall_view_is_clipped_at_the_tallest_frame` | tall view clipped at the tallest frame (140) | launcher-inline-long |
| `torchsnap-app/windows/launcher/inline_tests.rs:1381` `the_selected_view_fills_its_frame_with_the_selection` | selection fills the view frame, goes to a row after down | launcher-inline, launcher-inline-row-selected |
| `torchsnap-app/windows/launcher/inline_tests.rs:1420` `a_clipped_view_keeps_its_beginning_and_loses_its_end` | clipped view keeps its beginning, 12 pt top padding | launcher-inline-long |
| `torchsnap-app/windows/launcher/row_confirm_tests.rs:408` `a_one_row_list_leaves_room_for_the_question` | question dialog stays inside a one-row card | launcher-row-confirm |
| `torchsnap-app/windows/launcher/view_tests.rs:748` `the_query_field_shows_no_focus_ring_while_the_person_types` | no focus ring on the query field | launcher |
| `torchsnap-app/windows/launcher/view_tests.rs:1747` `the_notice_sits_above_the_results` | notice and results stack (card height with a notice) | launcher-crash-notice |
| `torchsnap-app/windows/launcher/view_tests.rs:1981` `the_card_draws_at_the_top_of_the_window_whatever_its_height` | card starts at CARD_TOP_OFFSET | launcher, launcher-inline |
| `torchsnap-app/windows/launcher/view_tests.rs:2195` `the_mascot_info_covers_the_card_and_wraps_a_long_text` | overlay equals the card, long text inset and wrapped | launcher-mascot-info |
| `torchsnap-app/windows/launcher/gadget_view/view_session_tests/scrolling_tests.rs:333` `a_list_in_the_launcher_shows_no_bar_at_rest_on_a_system_that_shows_scrollbars` | no scrollbar at rest on a list | launcher-view-list-end |
| `torchsnap-app/windows/launcher/gadget_view/view_session_tests/scrolling_tests.rs:348` `a_grid_in_the_launcher_shows_no_bar_at_rest_on_a_system_that_shows_scrollbars` | no scrollbar at rest on a grid | launcher-view-grid-full |
| `torchsnap-app/windows/settings/install/tests.rs:133` `no_request_means_no_review` | no review dialog without a request | settings-gadgets |
| `torchsnap-app/windows/settings/install/tests.rs:262` `without_pending_changes_there_is_no_restart_bar` | no restart bar without pending changes | settings-gadgets |
| `torchsnap-app/windows/settings/page_view/tests.rs:820` `a_settings_field_is_as_tall_as_a_small_button` | settings field as high as a small button, control width | settings-weather |
| `torchsnap-app/windows/settings/page_view/tests.rs:1063` `a_stats_tree_stands_in_the_rows_inset` | stats tree inset below its header row, ends with the Refresh button | settings-stats |
| `torchsnap-app/windows/settings/page_view/view_item_tests.rs:560` `the_message_of_a_view_item_stands_in_the_sections_inset` | view item message inset below the tree | settings-gadget-page-view-item-message |
| `torchsnap-app/windows/settings/page_view/view_item_tests.rs:593` `a_view_items_tree_stands_in_the_rows_inset` | view tree inset in its row | settings-gadget-page-view-item |
| `torchsnap-app/windows/settings/components/emblem/tests.rs:249` `at_rest_the_emblem_shows_its_frame_and_no_address` | emblem at rest, no address | settings-general-footer |
| `torchsnap-app/windows/settings/pages/gadget_tests.rs:184` `a_shortcut_without_a_problem_shows_no_sentence` | no problem sentence under a working shortcut | settings-builtin page (settings-calculator) |
| `torchsnap-app/windows/settings/pages/gadget_tests.rs:220` `with_a_global_shortcut_the_page_shows_no_command` | no trigger command with a global shortcut | settings-calculator |
| `torchsnap-app/windows/settings/pages/gadgets_tests.rs:495` `gadgets_that_cannot_be_removed_have_a_badge_and_no_button` | built-in/bundled rows: switch, badge, no Uninstall | settings-gadgets |
| `torchsnap-app/windows/settings/pages/general_tests.rs:535` `the_launcher_section_sits_between_the_shortcut_and_the_updates` | launcher section between shortcut and updates | settings-general-footer |
| `torchsnap-app/windows/settings/pages/general_tests.rs:553` `the_dock_switch_sits_under_launch_at_login` | dock switch under launch at login | settings-general |
| `torchsnap-app/windows/settings/pages/general_tests.rs:574` `the_startup_section_holds_both_switches` | startup section holds both switches | settings-general |
| `torchsnap-app/windows/settings/pages/general_tests.rs:628` `the_page_records_the_global_shortcut_where_the_app_registers_it` | global shortcut row, no desktop-shortcut text | settings-general |
| `torchsnap-app/windows/settings/pages/general_tests.rs:932` `the_about_section_sits_between_the_updates_and_the_footer` | about between updates and emblem | settings-general-footer |
| `torchsnap-app/windows/settings/pages/general_tests.rs:960` `the_page_no_longer_has_the_developer_switches` | no developer switches | settings-general-footer |
| `torchsnap-app/windows/settings/routes_tests.rs:121` `the_developer_page_opens_by_its_id` | developer page shows its rows | settings-developer |
| `torchsnap-app/windows/settings/view_tests.rs:616` `the_window_has_its_size_and_the_page_fills_what_the_sidebar_leaves` | sidebar width and full height, page fills the rest | settings-general |
| `torchsnap-app/windows/settings/view_tests.rs:809` `without_a_failure_the_window_shows_no_save_banner` | no save banner | settings-general |
| `torchsnap-app/windows/settings/view_tests.rs:1189` `a_system_that_shows_scrollbars_shows_the_pages_scrollbar` | page scrollbar shown on a system that shows bars | settings-general |
| `torchsnap-app/windows/update/view_tests.rs:300` `a_download_shows_the_notes_below_its_progress` | notes and copy button below the progress | update-downloading |
| `torchsnap-app/windows/update/view_tests.rs:314` `an_install_shows_the_notes_below_its_bar` | notes below the bar while installing | update-ready |
| `torchsnap-app/windows/update/view_tests.rs:329` `a_failed_download_shows_the_notes_below_the_failure` | notes below the failure | update-failed |
| `torchsnap-app/windows/welcome/view_tests.rs:324` `a_rejected_launcher_shortcut_is_named_on_the_last_page_instead_of_the_instruction` | problem replaces the instruction (rejected shortcut) | welcome-done-problem |
| `torchsnap-app/windows/welcome/view_tests.rs:390` `a_working_launcher_shortcut_keeps_the_instruction` | instruction, no problem | welcome-done |
| `torchsnap-app/windows/welcome/view_tests.rs:549` `the_shortcut_page_has_no_problem_note_when_the_shortcut_works` | recorder, no problem note | welcome-shortcut |
| `torchsnap-app/windows/welcome/view_tests.rs:767` `both_switches_stay_inside_the_page` | both switches inside the page | welcome-choices |
| `torchsnap-app/windows/welcome/view_tests.rs:1228` `the_last_page_has_no_mascot_without_the_export` | no mascot without the export | welcome-done |
| `torchsnap-ui/controls/button_tests.rs:34` `an_icon_button_is_a_square_of_its_height` | icon button is square at control size | button-icon |
| `torchsnap-ui/controls/button_tests.rs:142` `the_focus_ring_stands_off_the_button_and_follows_its_corners` | ring offset | button-keyboard-focus |
| `torchsnap-ui/controls/error_details_tests.rs:24` `the_message_box_is_found_by_the_id_and_the_button_sits_below_it` | banner and copy button, order | error-details-default |
| `torchsnap-ui/controls/error_details_tests.rs:34` `the_message_box_is_drawn_in_the_error_colours` | banner and copy button, order | error-details-default |
| `torchsnap-ui/controls/field_frame_tests.rs:109` `a_frame_is_small_unless_told_otherwise` | frame height | text-field-with-text |
| `torchsnap-ui/controls/field_frame_tests.rs:172` `the_border_is_the_input_border_and_turns_danger_while_invalid` | danger border | text-field-invalid |
| `torchsnap-ui/controls/progress_bar_tests.rs:230` `a_pulsing_bar_fills_the_whole_track` | pulsing fill | progress-bar-pulsing |
| `torchsnap-ui/controls/progress_bar_tests.rs:260` `the_track_is_drawn_in_the_track_colour_in_both_appearances` | track colour | progress-bar-partial |
| `torchsnap-ui/controls/select_tests.rs:100` `the_closed_control_is_as_high_as_a_button_of_its_size_and_draws_no_list` | closed trigger height per size, no list | shared-states-small |
| `torchsnap-ui/controls/select_tests.rs:121` `a_select_is_small_unless_told_otherwise` | default size is small | select-selected |
| `torchsnap-ui/controls/select_tests.rs:155` `the_open_list_is_as_high_as_its_rows_and_scrolls_beyond_the_cap` | list and row height | select-open |
| `torchsnap-ui/controls/select_tests.rs:178` `the_list_is_as_wide_as_the_control` | list as wide as trigger | select-open |
| `torchsnap-ui/controls/shortcut_recorder_tests.rs:227` `the_waiting_line_is_drawn_while_a_recording_has_no_key_yet` | waiting line only while recording | shortcutrecorder-recording-waiting |
| `torchsnap-ui/controls/slider_tests.rs:290` `the_track_fills_the_row_next_to_the_value_text` | track width beside the value | slider-default |
| `torchsnap-ui/controls/slider_tests.rs:336` `the_thumb_and_the_rail_are_centred_across_the_track` | thumb centred on the track | slider-default |
| `torchsnap-ui/controls/switch_tests.rs:150` `a_switch_at_rest_has_its_thumb_at_the_end_of_its_state` | thumb end by state | switch-off / switch-on |
| `torchsnap-ui/controls/switch_tests.rs:222` `the_switch_takes_its_fixed_size` | fixed size | switch-off / switch-on |
| `torchsnap-ui/layout/banner_tests.rs:208` `a_banner_without_buttons_draws_none` | no buttons without handlers | banner-error |
| `torchsnap-ui/layout/hint_bar_tests.rs:460` `hints_that_fit_leave_nothing_out_and_show_no_more_hint` | all hints fit, no more hint | hint-bar-one-line |
| `torchsnap-ui/layout/row_note_tests.rs:11` `a_one_line_note_is_its_line_high_and_carries_no_spacing` | note is one line, no spacing of its own | row-note-refused-value |
| `torchsnap-ui/layout/row_tests.rs:73` `a_row_alone_has_no_spacing` | row height without spacing, control flush right | section-rows |
| `torchsnap-ui/layout/row_tests.rs:98` `a_description_that_wraps_grows_the_row_and_stays_inside_it` | row grows, control centred | row-wrapping-description |
| `torchsnap-ui/layout/section_tests.rs:81` `a_child_stands_in_the_sections_inset` | child inset, hairline spacing | section-rows |
| `torchsnap-ui/layout/section_tests.rs:97` `the_hairline_spans_the_card_between_two_frames` | child inset, hairline spacing | section-rows |
| `torchsnap-ui/layout/section_tests.rs:117` `a_note_has_the_inset_above_and_below` | note inset | row-note-refused-value |
| `torchsnap-ui/layout/sidebar_tests.rs:34` `the_groups_keep_their_gaps_in_the_scrolling_column` | item and group gaps | sidebar-groups |
| `torchsnap-ui/layout/sidebar_tests.rs:78` `a_long_name_stays_on_one_line_inside_its_item` | long name cut to one line | sidebar-long-names |
| `torchsnap-ui/layout/sidebar_tests.rs:117` `the_sidebar_has_its_width_and_pads_its_first_group` | width and padding | sidebar-groups |
| `torchsnap-ui/layout/sidebar_tests.rs:135` `room_for_the_title_bar_pushes_the_groups_down` | room for the title bar | settings-general |
| `torchsnap-ui/layout/sidebar_tests.rs:464` `the_heavier_label_of_the_selected_item_shifts_no_layout` | selected label shifts nothing | sidebar-groups |
| `torchsnap-ui/layout/window_chrome/tests.rs:39` `the_title_strip_takes_its_height_and_the_content_the_rest` | title strip height, centred title | window-chrome-titled |
| `torchsnap-ui/layout/window_chrome/tests.rs:56` `the_title_is_centred` | title strip height, centred title | window-chrome-titled |
| `torchsnap-ui/layout/window_chrome/tests.rs:69` `without_a_title_the_system_frame_draws_no_bar` | no bar without a title | window-chrome-untitled |
| `torchsnap-ui/layout/window_chrome/tests.rs:262` `the_buttons_sit_in_the_bar_on_their_side` | buttons in the bar, order | window-chrome-client-titled |
| `torchsnap-ui/layout/window_chrome/tests.rs:327` `an_untitled_bar_floats_over_the_content` | untitled bar floats over content | window-chrome-client-untitled |
| `torchsnap-ui/layout/window_chrome/window_buttons_tests.rs:69` `the_maximize_button_of_a_maximized_window_restores` | restore glyph on a maximized window | window-chrome-client-maximized / -client-titled |
| `torchsnap-ui/markdown/view_tests.rs:138` `every_block_kind_is_drawn` | every block kind drawn | markdownview-code-and-inline-styles + markdownview-release-notes |
| `torchsnap-ui/overlay/modal_tests.rs:121` `the_scrim_covers_the_window_and_the_card_is_capped` | scrim covers its box, card capped and centred | modal-confirm |
| `torchsnap-ui/overlay/modal_tests.rs:204` `a_modal_in_a_positioned_box_covers_that_box` | scrim covers its box, card capped and centred | modal-confirm |
| `torchsnap-ui/overlay/popover_tests.rs:126` `an_open_popover_sits_below_its_trigger_aligned_to_its_left_edge` | content below, left aligned, gap | popover-open |
| `torchsnap-ui/primitive/facts_tests.rs:57` `the_values_of_facts_as_rows_start_at_one_x_position` | values in one column | components-facts |
| `torchsnap-ui/primitive/tests.rs:335` `a_wrapping_text_in_a_row_shrinks_to_the_room_its_neighbours_leave` | wrapping text shrinks beside its neighbour | primitives-text-in-a-row |
| `torchsnap-ui/primitive/tests.rs:940` `a_card_centres_short_content` | short content centred at minimum height | components-card |
| `torchsnap-ui/primitive/tests.rs:1012` `a_virtual_list_draws_the_sent_rows_and_the_placeholder_after_them` | sent rows and placeholder drawn | primitives-virtual-list-with-sections |
| `torchsnap-ui/primitive/tests.rs:1845` `the_row_selected_by_index_draws_selected` | selected row drawn at its place | primitives-virtual-list-with-sections |
| `torchsnap-ui/primitive/tests.rs:2076` `a_long_virtual_list_shows_its_scrollbar` | long list shows its thumb | primitives-virtual-list-with-sections |
| `torchsnap-ui/scroll/columns_tests.rs:382` `the_titles_sit_after_the_leading_inset_in_the_widths_and_gaps` | title and handle positions; one handle | column-header-console-columns |
| `torchsnap-ui/scroll/columns_tests.rs:472` `only_a_draggable_column_has_a_handle` | title and handle positions; one handle | column-header-console-columns |
| `torchsnap-ui/scroll/scroll_view_tests.rs:178` `content_that_fits_shows_no_thumb` | no thumb when the content fits | settings-weather (page that fits) |
| `torchsnap-ui/scroll/scroll_view_tests.rs:365` `the_thumb_is_centred_in_the_strip_of_the_track` | thumb centred in its strip; shown | scroll-view-overflowing |
| `torchsnap-ui/scroll/scroll_view_tests.rs:400` `a_system_that_shows_scrollbars_shows_the_bar` | thumb centred in its strip; shown | scroll-view-overflowing |
| `torchsnap-ui/tests/visual/stories/modal_tests.rs:11` `every_modal_story_draws_its_card_inside_the_story` | every modal story shows its card | modal-* |
| `torchsnap-ui/tests/visual/stories/select_tests.rs:11` `every_story_is_drawn_and_the_open_ones_show_their_list` | stories drawn, open ones show the list | select-* |
| `torchsnap-ui/tests/visual/stories/shortcut_recorder_tests.rs:39` `every_recorder_story_is_drawn` | rows drawn, hint line adds height | shortcutrecorder-* |
| `torchsnap-ui/tests/visual/stories/shortcut_recorder_tests.rs:46` `a_recording_story_has_a_hint_line_below_the_row` | rows drawn, hint line adds height | shortcutrecorder-* |
| `torchsnap-ui/tests/visual/stories/tests.rs:69` `every_registered_story_is_drawn_with_a_height` | every story has a height | every story reference |

## Class B: layout only, no picture of that state

New pictures that would each take over several of these:

- A "sizing" primitives story (grid span and start, flex growth under wrappers, shrink and gap rules): the `sizing_tests.rs` and `primitive/tests.rs` flex cases.
- A console, launcher and settings scene at minimum window size: the small-window cases.
- One scroll story with an always-shown bar on both axes: the strip reservation cases in `scroll_view_tests.rs` and `virtual_list_tests.rs`.
- A story of keyboard-focused controls (banner button, outline button, sidebar item, select, disclosure): the focus ring cases.
- A popover story at the window edges and inside a card: the placement cases.
- A settings gadget page with every notice kind and a pending restart: the notice stacking cases.
- A welcome last page with a shortcut problem of each kind, and the no-global-shortcut variant.

| Test (file:line) | State no picture shows |
|---|---|
| `torchsnap-app/windows/launcher/components/launcher_footer_tests.rs:44` `the_hints_of_an_entry_stand_under_the_footers_name` | footer with exactly one hint |
| `torchsnap-app/windows/launcher/components/launcher_footer_tests.rs:75` `six_long_hints_stay_on_one_line_and_end_in_a_more_hint` | six long hints |
| `torchsnap-app/components/shortcut_section_tests.rs:322` `a_missing_shortcut_shows_its_note_and_no_blank_cap` | missing shortcut: note, no cap |
| `torchsnap-app/components/shortcut_section_tests.rs:353` `a_label_is_drawn` | a labelled shortcut row in the shortcut section |
| `torchsnap-app/windows/console/view_tests.rs:157` `a_gap_marker_in_the_list_leaves_the_last_row_inside_the_list` | gap marker + followed tail (no reference has a gap row) |
| `torchsnap-app/windows/console/view_tests.rs:466` `the_record_list_draws_its_focus_ring_along_its_own_edge` | keyboard focus on the record list |
| `torchsnap-app/windows/console/view_tests.rs:487` `the_filter_draws_its_focus_ring_round_its_field_frame` | keyboard focus on the filter |
| `torchsnap-app/windows/console/view_tests.rs:569` `the_ring_of_the_copy_button_paints_over_the_hovered_row_below` | focused copy button over a hovered row (ring paint order) |
| `torchsnap-app/windows/console/view_tests.rs:1480` `the_strip_keeps_its_height_when_the_record_hints_appear` | strip before/after selection (no console reference is without selection) |
| `torchsnap-app/windows/console/view_tests.rs:1560` `the_strip_is_as_high_with_the_record_hints_as_without_at_the_narrowest_width` | same, at 700 pt |
| `torchsnap-app/windows/console/view_tests.rs:1664` `the_widest_clock_fits_on_one_line_at_any_scale` | scale factors 1.0 and 1.5 |
| `torchsnap-app/windows/console/view_tests.rs:1687` `a_long_source_name_is_not_cut_off` | long source name |
| `torchsnap-app/windows/console/view_tests.rs:1766` `the_open_source_filter_gives_every_source_but_all_a_dot` | open source select (dots per option) |
| `torchsnap-app/windows/console/view_tests.rs:1788` `the_source_column_holds_the_dot_and_the_longest_name` | long source name (exact column width) |
| `torchsnap-app/windows/console/view_tests.rs:1980` `the_fields_wrap_inside_the_list_instead_of_running_past_its_edge` | long field value at 700 pt |
| `torchsnap-app/windows/console/view_tests.rs:2006` `every_field_is_an_item_of_its_own_that_wraps_a_long_value_inside_the_word` | long field value at 700 pt (console shows it at 900 only) |
| `torchsnap-app/windows/console/view_tests.rs:2805` `a_gap_between_two_days_puts_the_divider_before_the_later_record` | gap between two days |
| `torchsnap-app/windows/console/view_tests.rs:2821` `a_gap_inside_one_day_adds_no_divider` | gap inside one day |
| `torchsnap-app/windows/console/view_tests.rs:3147` `a_thread_chip_takes_room_from_the_filter_beside_the_operation_chip` | thread chip and operation chip together |
| `torchsnap-app/windows/console/view_tests.rs:3327` `many_threads_wrap_with_the_fields_inside_the_list` | twelve threads at 700 pt |
| `torchsnap-app/windows/launcher/inline_tests.rs:818` `a_scrolling_div_of_an_inline_view_shows_no_bar_at_rest_on_a_system_that_shows_scrollbars` | scrolling div in an inline view, system showing scrollbars |
| `torchsnap-app/windows/launcher/inline_tests.rs:1306` `a_short_view_is_as_tall_as_the_smallest_frame` | view lower than the smallest frame |
| `torchsnap-app/windows/launcher/inline_tests.rs:1327` `a_long_text_wraps_into_a_taller_frame` | short vs long text height |
| `torchsnap-app/windows/launcher/inline_tests.rs:1334` `max_lines_keeps_a_long_text_to_its_lines` | max_lines of one |
| `torchsnap-app/windows/launcher/inline_tests.rs:1408` `a_stretched_stack_draws_with_the_height_of_its_children` | stretched column of two texts |
| `torchsnap-app/windows/launcher/inline_tests.rs:1434` `a_view_below_the_smallest_frame_sits_in_its_middle` | one small line centred in the smallest frame |
| `torchsnap-app/windows/launcher/view_tests.rs:1371` `the_save_failure_comes_above_the_notice_of_a_failed_gadget` | save-failure row above a gadget notice |
| `torchsnap-app/windows/launcher/view_tests.rs:1389` `the_recovery_notice_comes_above_the_save_failure` | recovery row above save-failure row |
| `torchsnap-app/windows/launcher/view_tests.rs:1726` `without_failures_there_is_no_notice` | empty query, no notice, no results |
| `torchsnap-app/windows/launcher/view_tests.rs:3869` `a_one_row_card_shows_the_list_whole_inside_the_window` | one-row card with the hidden-hint list open |
| `torchsnap-app/windows/launcher/gadget_view/view_session_tests/layout_tests.rs:45` `a_view_is_as_tall_as_its_content_and_the_card_follows` | view as tall as two single rows, card ends with footer |
| `torchsnap-app/windows/launcher/gadget_view/view_session_tests/layout_tests.rs:95` `a_view_whose_root_asks_for_all_of_the_height_gets_the_whole_area` | root asking for all of the height |
| `torchsnap-app/windows/launcher/gadget_view/view_session_tests/overlay_tests.rs:694` `a_views_overlay_darkens_the_whole_card` | gadget overlay darkens the whole card |
| `torchsnap-app/windows/launcher/gadget_view/view_session_tests/pictures_tests.rs:167` `a_picture_already_known_shows_in_the_frame_after_its_first` | placeholder of a picture without bytes |
| `torchsnap-app/windows/launcher/gadget_view/view_session_tests/pictures_tests.rs:430` `a_picture_the_session_holds_no_bytes_for_keeps_the_still_placeholder` | placeholder as wide as its frame |
| `torchsnap-app/windows/launcher/gadget_view/view_session_tests/scrolling_tests.rs:404` `a_scrolling_div_in_the_launcher_shows_no_bar_at_rest_on_a_system_that_shows_scrollbars` | scrolling div, no bar at rest |
| `torchsnap-app/windows/launcher/gadget_view/view_session_tests/scrolling_tests.rs:415` `a_div_of_overflow_scroll_in_the_launcher_keeps_its_bar` | div with overflow scroll keeps its bar |
| `torchsnap-app/windows/settings/install/tests.rs:398` `the_ring_of_the_copy_button_in_the_review_body_is_not_cut_off` | keyboard focus on the copy button in a failed review |
| `torchsnap-app/windows/settings/install/tests.rs:433` `the_ring_of_a_control_in_a_dimmed_gadget_row_is_not_faded` | keyboard focus on Retry in a dimmed gadget row |
| `torchsnap-app/windows/settings/install/tests.rs:495` `a_long_review_in_a_tall_window_shows_every_permission_without_scrolling` | long review in a tall window |
| `torchsnap-app/windows/settings/install/tests.rs:535` `a_long_failure_in_a_short_window_keeps_the_card_inside_the_window` | long failure text in the default window |
| `torchsnap-app/windows/settings/page_view/tests.rs:618` `a_focused_text_field_draws_its_focus_ring_round_its_frame` | focus ring on a settings text field |
| `torchsnap-app/windows/settings/page_view/tests.rs:750` `a_refused_draft_draws_the_danger_border_and_escape_clears_it` | refused number draft (danger border) |
| `torchsnap-app/windows/settings/page_view/tests.rs:1030` `an_action_message_stands_in_the_sections_inset` | action message below an action item |
| `torchsnap-app/windows/settings/page_view/tests.rs:1199` `without_a_renderer_a_shortcut_item_shows_its_stored_accelerator` | shortcut item without renderer |
| `torchsnap-app/windows/settings/page_view/view_item_tests.rs:316` `a_scrolling_div_in_a_page_follows_the_system_and_shows_its_bar_where_the_system_does` | scrolling div in a settings page on a system showing bars |
| `torchsnap-app/windows/settings/pages/developer_tests.rs:82` `the_page_has_the_level_the_path_the_button_and_the_three_switches` | developer page whole (settings-developer cuts off the dev console switch below the fold) |
| `torchsnap-app/windows/settings/components/emblem/tests.rs:745` `the_focus_ring_stands_the_reach_off_the_picture` | keyboard focus on the emblem link |
| `torchsnap-app/windows/settings/pages/gadget_tests.rs:148` `a_gadget_without_a_page_has_the_switch_and_nothing_more` | gadget page without declared settings |
| `torchsnap-app/windows/settings/pages/gadget_tests.rs:170` `a_shortcut_item_shows_the_problem_of_its_settings_key` | shortcut problem on a gadget page |
| `torchsnap-app/windows/settings/pages/gadgets_tests.rs:481` `a_gadget_removed_on_restart_has_no_button` | row pending removal |
| `torchsnap-app/windows/settings/pages/gadgets_tests.rs:579` `each_gadget_the_loader_skipped_gets_a_card_and_a_clean_start_gets_none` | two load-failure banners |
| `torchsnap-app/windows/settings/pages/gadgets_tests.rs:673` `the_banner_of_a_failure_that_is_no_archive_of_the_gadgets_directory_offers_no_uninstall` | four load failures without Uninstall |
| `torchsnap-app/windows/settings/pages/gadgets_tests.rs:715` `the_banner_of_a_failed_load_whose_id_a_loaded_gadget_has_offers_no_uninstall` | load failure whose id is taken |
| `torchsnap-app/windows/settings/pages/gadgets_tests.rs:777` `a_switched_off_gadget_shows_no_failure_card` | switched-off gadget with a start failure |
| `torchsnap-app/windows/settings/pages/gadgets_tests.rs:851` `host_notes_show_one_card_each_on_a_running_gadget` | two host notes on a list row |
| `torchsnap-app/windows/settings/pages/gadgets_tests.rs:881` `host_notes_stay_on_a_gadget_that_is_turned_off` | host note on a switched-off row |
| `torchsnap-app/windows/settings/pages/gadgets_tests.rs:902` `host_notes_show_beside_the_cause_of_a_crash` | crash card and host note together |
| `torchsnap-app/windows/settings/pages/gadgets_tests.rs:925` `host_notes_show_beside_a_start_failure_and_a_problem` | host note, problem and failure together |
| `torchsnap-app/windows/settings/pages/gadgets_tests.rs:948` `the_card_of_a_gadget_removed_on_restart_offers_no_retry` | restart bar holds the only action |
| `torchsnap-app/windows/settings/pages/gadgets_tests.rs:1110` `a_permission_list_the_scene_asks_for_starts_open_and_the_others_stay_closed` | permission card open |
| `torchsnap-app/windows/settings/pages/general_tests.rs:588` `without_a_dock_the_page_has_no_dock_switch` | no dock |
| `torchsnap-app/windows/settings/pages/general_tests.rs:601` `without_a_login_item_the_page_has_no_login_switch` | no login item |
| `torchsnap-app/windows/settings/pages/general_tests.rs:615` `without_both_the_page_has_no_startup_section` | neither |
| `torchsnap-app/windows/settings/pages/general_tests.rs:637` `without_a_global_shortcut_the_page_explains_the_desktop_shortcut` | no global shortcut |
| `torchsnap-app/windows/settings/pages/general_tests.rs:750` `without_a_file_to_open_the_about_section_is_left_out` | no acknowledgements file |
| `torchsnap-app/windows/settings/routes_tests.rs:103` `the_host_pages_show_their_declared_pages` | appearance / frecency / website-metadata pages (no window reference) |
| `torchsnap-app/windows/settings/routes_tests.rs:129` `a_gadget_without_a_page_keeps_the_placeholder` | placeholder of a gadget without page |
| `torchsnap-app/windows/settings/view_tests.rs:263` `without_gadgets_the_sidebar_has_no_gadgets_group` | sidebar without gadgets |
| `torchsnap-app/windows/settings/view_tests.rs:302` `the_page_of_a_failed_gadget_removed_on_restart_offers_no_retry` | gadget page, failure with pending removal |
| `torchsnap-app/windows/settings/view_tests.rs:377` `a_crash_note_of_a_gadget_that_is_switched_on_shows_no_banner` | gadget page, crash note while on |
| `torchsnap-app/windows/settings/view_tests.rs:437` `the_page_of_a_gadget_shows_every_notice_of_it` | gadget page with every notice kind |
| `torchsnap-app/windows/settings/view_tests.rs:459` `the_page_of_a_switched_off_gadget_shows_the_hosts_notes` | switched-off gadget page with host notes |
| `torchsnap-app/windows/settings/view_tests.rs:475` `the_page_of_a_gadget_says_what_waits_for_a_restart` | gadget page waiting for restart |
| `torchsnap-app/windows/settings/view_tests.rs:507` `the_page_of_a_gadget_lists_its_view_prefixes_apart_with_their_views` | view prefixes listed apart |
| `torchsnap-app/windows/settings/view_tests.rs:636` `at_the_minimum_size_the_page_keeps_a_usable_width` | minimum window size |
| `torchsnap-app/windows/settings/view_tests.rs:748` `the_drawn_window_buttons_sit_in_a_strip_the_page_and_sidebar_leave_free` | drawn window buttons over the settings window |
| `torchsnap-app/windows/settings/view_tests.rs:859` `the_banner_shows_on_a_gadget_page_too` | save banner on a gadget page |
| `torchsnap-app/windows/settings/view_tests.rs:887` `the_shortcut_row_keeps_its_own_message_while_the_banner_shows` | banner plus shortcut row message |
| `torchsnap-app/windows/update/view_tests.rs:224` `an_offer_without_pending_changes_shows_no_hint` | offer without pending changes: no hint |
| `torchsnap-app/windows/update/view_tests.rs:335` `phases_without_an_offer_show_no_notes` | phases without an offer: no notes |
| `torchsnap-app/windows/update/view_tests.rs:370` `a_failed_check_after_an_offer_shows_no_notes` | failed check after an offer |
| `torchsnap-app/windows/welcome/view_tests.rs:360` `a_launcher_shortcut_taken_by_a_gadget_is_named_on_the_last_page` | last page, shortcut taken |
| `torchsnap-app/windows/welcome/view_tests.rs:371` `an_invalid_launcher_shortcut_is_named_on_the_last_page` | last page, invalid shortcut |
| `torchsnap-app/windows/welcome/view_tests.rs:382` `without_a_launcher_shortcut_the_last_page_asks_for_none_and_says_so` | last page, no shortcut set |
| `torchsnap-app/windows/welcome/view_tests.rs:530` `the_shortcut_page_shows_the_recorder_and_a_problem_of_the_shortcut` | shortcut page with a problem note |
| `torchsnap-app/windows/welcome/view_tests.rs:581` `without_a_global_shortcut_the_shortcut_page_explains_the_desktop_shortcut` | shortcut page without global shortcut |
| `torchsnap-app/windows/welcome/view_tests.rs:599` `without_a_global_shortcut_the_last_page_asks_for_the_desktop_shortcut` | last page without global shortcut |
| `torchsnap-app/windows/welcome/view_tests.rs:737` `a_long_system_error_stays_inside_the_smallest_window` | long error at minimum size |
| `torchsnap-app/windows/welcome/view_tests.rs:1070` `the_drawn_bar_offers_no_close_and_the_systems_close_is_refused` | client decorations on the welcome window |
| `torchsnap-app/windows/welcome/view_tests.rs:1212` `snappy_stands_on_the_last_page_when_the_export_is_there` | last page with the mascot |
| `torchsnap-ui/controls/button_tests.rs:72` `the_icon_sits_before_the_label_at_the_padding` | icon inset for other sizes |
| `torchsnap-ui/controls/button_tests.rs:167` `the_ring_of_an_outline_button_stands_off_its_border` | outline button ring |
| `torchsnap-ui/controls/copy_button_tests.rs:129` `both_states_take_the_height_of_the_button` | copy button in the copied state |
| `torchsnap-ui/controls/copy_button_tests.rs:160` `an_icon_button_is_a_square_that_keeps_its_size_when_copied` | copy button in the copied state |
| `torchsnap-ui/controls/disclosure_tests.rs:103` `the_ring_stands_off_the_header_with_grown_corners` | focus ring on a disclosure header |
| `torchsnap-ui/controls/field_frame_tests.rs:89` `a_frame_is_as_high_as_a_button_of_its_size` | ring and padding of field frames |
| `torchsnap-ui/controls/field_frame_tests.rs:140` `the_ring_stands_off_the_frame_by_the_reach` | ring and padding of field frames |
| `torchsnap-ui/controls/field_frame_tests.rs:242` `the_text_line_is_as_high_as_the_text_of_a_control` | ring and padding of field frames |
| `torchsnap-ui/controls/interaction_tests.rs:149` `the_ring_of_an_interactive_element_stands_off_it_with_grown_corners` | focus ring |
| `torchsnap-ui/controls/select_tests.rs:83` `only_an_option_with_a_dot_draws_one_before_its_label` | option with a dot |
| `torchsnap-ui/controls/select_tests.rs:133` `the_visible_box_is_as_wide_as_the_width_it_is_given` | explicit width, border |
| `torchsnap-ui/controls/select_tests.rs:551` `a_disabled_select_never_shows_an_open_list` | disabled with default_open |
| `torchsnap-ui/controls/select_tests.rs:575` `the_ring_stands_off_the_box_by_the_reach` | focus ring on a select |
| `torchsnap-ui/controls/select_tests.rs:690` `a_select_at_the_bottom_opens_its_list_above_inside_the_window` | select opening upwards at the bottom |
| `torchsnap-ui/layout/banner_tests.rs:178` `the_rings_of_the_buttons_stand_off_them_with_grown_corners` | focus ring on banner buttons |
| `torchsnap-ui/layout/hint_bar_tests.rs:288` `a_flowing_bar_wraps_whole_hints_onto_a_second_line` | flowing hint bar that wraps (no story) |
| `torchsnap-ui/layout/hint_bar_tests.rs:479` `hints_that_do_not_fit_make_way_for_the_more_hint` | bar at another narrow width |
| `torchsnap-ui/layout/hint_bar_tests.rs:504` `the_hints_that_stay_are_the_first_ones_in_order` | bar at another narrow width |
| `torchsnap-ui/layout/hint_bar_tests.rs:549` `a_primary_hint_wider_than_the_bar_is_cut_and_the_others_make_way` | primary hint wider than the bar |
| `torchsnap-ui/layout/hint_bar_tests.rs:567` `a_primary_hint_alone_wider_than_the_bar_is_cut_without_a_more_hint` | primary hint wider than the bar |
| `torchsnap-ui/layout/hint_bar_tests.rs:582` `a_bar_without_a_primary_hint_keeps_the_others_on_the_right` | bar without a primary hint |
| `torchsnap-ui/layout/hint_bar_tests.rs:593` `without_a_primary_hint_the_others_still_make_way_for_the_more_hint` | bar without a primary hint |
| `torchsnap-ui/layout/hint_bar_tests.rs:732` `the_list_of_a_bar_in_the_left_half_of_the_window_starts_at_the_hint` | open more list, placement |
| `torchsnap-ui/layout/hint_bar_tests.rs:744` `the_list_of_a_bar_in_the_right_half_of_the_window_ends_at_the_hint` | open more list, placement |
| `torchsnap-ui/layout/search_row_tests.rs:24` `the_trailing_margin_moves_the_element_left_of_the_padding` | trailing margin parameter |
| `torchsnap-ui/layout/sidebar_tests.rs:320` `the_ring_stands_off_the_focused_item_with_grown_corners_and_follows_the_arrows` | focus ring on a sidebar item |
| `torchsnap-ui/layout/sidebar_tests.rs:792` `the_sidebar_rounds_the_window_corners_it_fills` | sidebar with drawn window corners |
| `torchsnap-ui/layout/window_chrome/client_frame_tests.rs:53` `a_tiled_edge_has_no_margin_and_no_grip` | partly tiled window |
| `torchsnap-ui/layout/window_chrome/tests.rs:243` `a_window_that_may_not_close_draws_no_close_button` | window that may not close |
| `torchsnap-ui/markdown/view_tests.rs:152` `an_empty_document_takes_no_height` | empty markdown document |
| `torchsnap-ui/markdown/view_tests.rs:270` `the_focused_link_is_drawn_with_a_tinted_background` | focused link tint |
| `torchsnap-ui/overlay/modal_tests.rs:501` `a_body_taller_than_the_window_scrolls_inside_a_card_that_fits_the_window` | body taller than the window |
| `torchsnap-ui/overlay/popover_tests.rs:116` `a_closed_popover_draws_only_its_trigger` | closed popover |
| `torchsnap-ui/overlay/popover_tests.rs:139` `a_trigger_near_the_bottom_opens_the_content_above_without_covering_it` | popover placement near window edges |
| `torchsnap-ui/overlay/popover_tests.rs:157` `a_trigger_at_the_top_edge_opens_below` | popover placement near window edges |
| `torchsnap-ui/overlay/popover_tests.rs:165` `a_trigger_at_the_right_edge_keeps_the_content_inside_the_window` | popover placement near window edges |
| `torchsnap-ui/overlay/popover_tests.rs:179` `a_trigger_at_the_left_edge_keeps_the_content_inside_the_window` | popover placement near window edges |
| `torchsnap-ui/overlay/popover_tests.rs:187` `content_taller_than_the_room_is_capped_to_the_window` | popover placement near window edges |
| `torchsnap-ui/overlay/popover_tests.rs:202` `the_content_can_be_as_wide_as_the_trigger` | content as wide as the trigger |
| `torchsnap-ui/overlay/popover_tests.rs:410` `content_in_an_area_opens_above_a_trigger_at_its_bottom_edge` | popover inside an area |
| `torchsnap-ui/overlay/popover_tests.rs:423` `content_taller_than_its_area_is_capped_inside_it` | popover inside an area |
| `torchsnap-ui/overlay/popover_tests.rs:438` `a_trigger_at_the_right_of_an_area_gets_content_ending_at_its_right_edge` | popover inside an area |
| `torchsnap-ui/overlay/popover_tests.rs:449` `a_trigger_at_the_left_of_an_area_keeps_the_content_at_its_left_edge` | popover inside an area |
| `torchsnap-ui/overlay/popover_tests.rs:458` `a_child_that_may_shrink_scrolls_in_the_height_the_room_leaves` | popover inside an area |
| `torchsnap-ui/overlay/tooltip_tests.rs:42` `the_tooltip_sits_below_the_button` | tooltip placed against its button / window edge |
| `torchsnap-ui/overlay/tooltip_tests.rs:101` `a_tooltip_near_the_right_edge_stays_inside_the_window` | tooltip placed against its button / window edge |
| `torchsnap-ui/primitive/corner_tests.rs:197` `padding_around_a_selected_row_keeps_it_off_the_corners` | rounded boxes with rows, lists, failed picture |
| `torchsnap-ui/primitive/corner_tests.rs:269` `a_rounded_div_that_scrolls_leaves_its_first_row_square` | rounded boxes with rows, lists, failed picture |
| `torchsnap-ui/primitive/corner_tests.rs:280` `a_virtual_list_in_a_rounded_div_leaves_its_selected_row_square` | rounded boxes with rows, lists, failed picture |
| `torchsnap-ui/primitive/corner_tests.rs:318` `a_failed_picture_fills_the_box_it_is_the_only_child_of` | rounded boxes with rows, lists, failed picture |
| `torchsnap-ui/primitive/facts_tests.rs:82` `a_value_too_long_for_its_column_is_cut_inside_the_column` | fact value too long |
| `torchsnap-ui/primitive/sizing_tests.rs:59` `a_span_and_a_start_place_a_grid_child_along_the_columns_only` | grid span/start and flex sizing under wrappers (one new story would cover all) |
| `torchsnap-ui/primitive/sizing_tests.rs:117` `a_growing_div_under_an_actionable_takes_the_free_room_of_a_flex_row` | grid span/start and flex sizing under wrappers (one new story would cover all) |
| `torchsnap-ui/primitive/sizing_tests.rs:124` `a_growing_div_under_a_pulse_takes_the_free_room_of_a_flex_row` | grid span/start and flex sizing under wrappers (one new story would cover all) |
| `torchsnap-ui/primitive/sizing_tests.rs:134` `a_spanning_actionable_cell_takes_two_columns` | grid span/start and flex sizing under wrappers (one new story would cover all) |
| `torchsnap-ui/primitive/sizing_tests.rs:149` `a_div_under_an_actionable_keeps_a_share_of_the_parent` | grid span/start and flex sizing under wrappers (one new story would cover all) |
| `torchsnap-ui/primitive/sizing_tests.rs:169` `a_zero_minimum_under_an_actionable_lets_the_row_shrink` | grid span/start and flex sizing under wrappers (one new story would cover all) |
| `torchsnap-ui/primitive/sizing_tests.rs:193` `a_start_in_a_grid_of_rows_counts_rows` | grid span/start and flex sizing under wrappers (one new story would cover all) |
| `torchsnap-ui/primitive/sizing_tests.rs:232` `a_sliding_band_spans_the_columns_its_div_names` | grid span/start and flex sizing under wrappers (one new story would cover all) |
| `torchsnap-ui/primitive/sizing_tests.rs:260` `a_div_without_a_parent_grid_ignores_its_span` | grid span/start and flex sizing under wrappers (one new story would cover all) |
| `torchsnap-ui/primitive/tests.rs:225` `an_item_does_not_shrink_below_its_content` | flex shrink / grow / vertical gap |
| `torchsnap-ui/primitive/tests.rs:235` `a_scroll_container_shrinks_to_its_parent` | flex shrink / grow / vertical gap |
| `torchsnap-ui/primitive/tests.rs:245` `a_growing_item_takes_the_free_room` | flex shrink / grow / vertical gap |
| `torchsnap-ui/primitive/tests.rs:262` `a_vertical_div_stacks_its_children` | flex shrink / grow / vertical gap |
| `torchsnap-ui/primitive/tests.rs:343` `a_text_that_does_not_wrap_keeps_its_line_in_a_row` | text in a row, other variants |
| `torchsnap-ui/primitive/tests.rs:350` `a_wrapping_text_in_a_div_that_does_not_shrink_keeps_its_line` | text in a row, other variants |
| `torchsnap-ui/primitive/tests.rs:467` `a_div_that_scrolls_both_ways_shows_a_bar_per_axis` | scrollbars of a div on both axes |
| `torchsnap-ui/primitive/tests.rs:489` `scroll_shows_its_track_with_nothing_to_scroll` | scrollbars of a div on both axes |
| `torchsnap-ui/primitive/tests.rs:509` `auto_shows_no_track_with_nothing_to_scroll` | scrollbars of a div on both axes |
| `torchsnap-ui/primitive/tests.rs:832` `a_slide_stands_still_under_reduce_motion` | slide under reduce motion |
| `torchsnap-ui/primitive/tests.rs:877` `a_clear_thick_border_keeps_its_room` | clear thick border |
| `torchsnap-ui/primitive/tests.rs:926` `a_card_keeps_tall_content_whole_from_its_top` | card with content taller than its maximum |
| `torchsnap-ui/primitive/tests.rs:954` `an_aspect_takes_the_height_from_the_width` | aspect ratio on a div |
| `torchsnap-ui/primitive/tests.rs:1074` `a_cells_actionable_fills_the_cell_so_a_full_size_child_does` | grid cell and row distribution in panes of several heights |
| `torchsnap-ui/primitive/tests.rs:1084` `a_grid_spreads_its_spare_height_between_whole_rows_and_keeps_its_cells_square` | grid cell and row distribution in panes of several heights |
| `torchsnap-ui/primitive/tests.rs:1103` `a_grid_in_an_exactly_fitting_pane_adds_no_space_between_its_rows` | grid cell and row distribution in panes of several heights |
| `torchsnap-ui/primitive/tests.rs:1112` `a_grid_in_a_pane_shorter_than_a_row_draws_a_natural_row_at_the_top` | grid cell and row distribution in panes of several heights |
| `torchsnap-ui/primitive/tests.rs:1122` `a_virtual_list_is_as_high_as_its_pane_however_many_rows_it_has` | list in a pane (scroll areas) |
| `torchsnap-ui/primitive/tests.rs:1992` `without_a_modal_area_an_overlays_scrim_covers_the_node_it_sits_in` | scrim of a view overlay without area |
| `torchsnap-ui/primitive/tests.rs:2087` `a_list_that_scrolls_sideways_shows_its_horizontal_scrollbar` | sideways scrolling list at rest |
| `torchsnap-ui/primitive/tests.rs:2778` `a_failed_picture_in_a_large_box_shows_the_glyph_centred_at_two_fifths_of_its_height` | failed picture glyph at other box sizes |
| `torchsnap-ui/primitive/tests.rs:2793` `the_glyph_of_a_failed_picture_stops_growing_at_48_points` | failed picture glyph at other box sizes |
| `torchsnap-ui/primitive/tests.rs:2801` `a_failed_picture_in_a_box_of_48_points_shows_the_glyph` | failed picture glyph at other box sizes |
| `torchsnap-ui/primitive/tests.rs:2811` `a_failed_picture_in_a_box_shorter_than_48_points_shows_no_glyph` | failed picture glyph at other box sizes |
| `torchsnap-ui/primitive/tests.rs:2819` `a_failed_picture_in_a_box_narrower_than_48_points_shows_no_glyph` | failed picture glyph at other box sizes |
| `torchsnap-ui/primitive/tests.rs:2825` `a_failed_picture_icon_of_the_largest_size_shows_no_glyph` | failed picture glyph at other box sizes |
| `torchsnap-ui/primitive/tests.rs:2863` `a_selected_row_the_list_has_not_been_sent_draws_its_placeholder_selected` | selected row that was not sent |
| `torchsnap-ui/primitive/tests.rs:2983` `a_focused_button_draws_the_focus_ring_outside_its_frame` | focus ring on a gadget view button |
| `torchsnap-ui/primitive/tests.rs:3537` `a_list_that_scrolls_sideways_ends_its_rows_above_an_always_shown_bar` | sideways scrolling list at rest |
| `torchsnap-ui/primitive/tests.rs:3543` `a_list_that_scrolls_sideways_fills_its_pane_on_a_hiding_system` | sideways scrolling list at rest |
| `torchsnap-ui/scroll/columns_tests.rs:397` `a_title_starts_after_the_lead_of_its_column_and_not_before` | column with a lead / narrow cell |
| `torchsnap-ui/scroll/columns_tests.rs:427` `the_handle_of_a_column_with_a_lead_stays_on_the_edge_of_the_whole_cell` | column with a lead / narrow cell |
| `torchsnap-ui/scroll/columns_tests.rs:450` `a_cell_takes_the_width_of_its_column_and_does_not_shrink` | column with a lead / narrow cell |
| `torchsnap-ui/scroll/scroll_view_tests.rs:139` `an_overflowing_view_shows_a_thumb_sized_to_the_viewport_share` | thumb size, insets, max sizes, content styling |
| `torchsnap-ui/scroll/scroll_view_tests.rs:149` `an_inset_track_starts_and_ends_inside_the_insets` | thumb size, insets, max sizes, content styling |
| `torchsnap-ui/scroll/scroll_view_tests.rs:251` `a_view_with_a_maximum_height_stops_there_and_scrolls_the_rest` | thumb size, insets, max sizes, content styling |
| `torchsnap-ui/scroll/scroll_view_tests.rs:282` `a_view_shrinks_as_a_flex_item_to_the_room_its_parent_leaves` | thumb size, insets, max sizes, content styling |
| `torchsnap-ui/scroll/scroll_view_tests.rs:307` `the_content_area_lays_out_its_children_as_styled_and_scrolls_the_rest` | thumb size, insets, max sizes, content styling |
| `torchsnap-ui/scroll/scroll_view_tests.rs:341` `a_child_of_the_content_area_takes_a_percentage_of_the_view` | thumb size, insets, max sizes, content styling |
| `torchsnap-ui/scroll/scroll_view_tests.rs:477` `a_vertical_bar_that_is_always_shown_leaves_the_content_a_strip_of_its_own` | strip reservation per axis (one story with a shown bar on both axes) |
| `torchsnap-ui/scroll/scroll_view_tests.rs:487` `a_horizontal_bar_that_is_always_shown_leaves_the_content_a_strip_of_its_own` | strip reservation per axis (one story with a shown bar on both axes) |
| `torchsnap-ui/scroll/scroll_view_tests.rs:497` `on_a_hiding_system_the_content_fills_the_view_on_both_axes` | strip reservation per axis (one story with a shown bar on both axes) |
| `torchsnap-ui/scroll/scroll_view_tests.rs:547` `with_both_axes_reserved_the_last_content_is_clear_of_both_bars` | strip reservation per axis (one story with a shown bar on both axes) |
| `torchsnap-ui/scroll/scroll_view_tests.rs:602` `a_view_with_a_maximum_height_keeps_the_strip_of_its_bar_inside_the_maximum` | strip reservation per axis (one story with a shown bar on both axes) |
| `torchsnap-ui/scroll/scroll_view_tests.rs:625` `a_view_with_a_maximum_width_keeps_the_strip_of_its_bar_inside_the_maximum` | strip reservation per axis (one story with a shown bar on both axes) |
| `torchsnap-ui/scroll/virtual_list_tests.rs:725` `a_list_that_scrolls_leaves_its_rows_a_strip_beside_an_always_shown_bar` | row width beside an always shown bar |
| `torchsnap-ui/scroll/virtual_list_tests.rs:735` `a_list_on_a_hiding_system_gives_its_rows_the_whole_width` | row width beside an always shown bar |
| `torchsnap-ui/scroll/virtual_list_tests.rs:742` `a_list_that_fits_reserves_no_strip` | row width beside an always shown bar |

## Class C: partly pictured

| Test (file:line) | Redundant part, and what is not |
|---|---|
| `torchsnap-app/components/shortcut_section_tests.rs:359` `a_hidden_label_still_names_the_recorder` | label absence is layout; accessible name is not |
| `torchsnap-app/windows/console/view_tests.rs:135` `the_counter_and_the_empty_note_follow_the_records` | empty-note presence before/after records (the rest asserts snapshot counts) |
| `torchsnap-app/windows/console/view_tests.rs:3382` `a_click_on_a_chip_shows_the_text_of_every_detail_under_the_row_and_a_second_click_hides_it` | expanded details layout is in console-details-expanded; click/collapse is not |
| `torchsnap-app/windows/launcher/components/inline_view_tests.rs:131` `the_frame_draws_its_content_and_reports_its_height` | frame height at MIN_CARD_HEIGHT is layout (frame with a tiny content); the value reported to on_measure is not |
| `torchsnap-app/windows/launcher/view_tests.rs:1022` `a_gadget_that_failed_to_start_is_named_in_a_notice_at_start` | notice presence and card height (launcher-crash-notice); the sentence is a value |
| `torchsnap-app/windows/launcher/view_tests.rs:1037` `a_gadget_the_loader_skipped_is_named_with_its_reason` | card height with one notice; the sentence is a value |
| `torchsnap-app/windows/launcher/view_tests.rs:1126` `a_recovered_settings_file_is_named_in_a_notice_with_the_file_one_click_away` | recovery row, buttons, height (launcher-startup-notice); the recovered path is a value |
| `torchsnap-app/windows/launcher/view_tests.rs:1351` `settings_that_could_not_be_saved_are_named_in_a_notice` | row, buttons, height (launcher-save-failed); error text and absence before are not |
| `torchsnap-app/windows/launcher/view_tests.rs:1701` `from_four_notices_on_the_third_row_counts_the_rest_and_only_leads_to_the_settings` | three rows, no dismiss on the third, height (launcher-crash-notice-more); the sentence is a value |
| `torchsnap-app/windows/launcher/view_tests.rs:1946` `the_card_follows_the_results_inside_a_window_of_one_height` | card heights per state; the unchanged window height is not |
| `torchsnap-app/windows/launcher/gadget_view/view_session_tests/confirm_tests.rs:42` `a_destructive_slot_asks_first_with_focus_on_the_action_button` | dialog present, card not moved (launcher-view-confirm); focus, keys, a11y not |
| `torchsnap-app/windows/launcher/gadget_view/view_session_tests/confirm_tests.rs:135` `a_click_on_the_confirmations_backdrop_runs_nothing` | scrim equals the card (launcher-view-confirm); click refusal not |
| `torchsnap-app/windows/launcher/gadget_view/view_session_tests/layout_tests.rs:69` `a_view_taller_than_the_area_stops_at_it_and_its_list_scrolls` | area capped at FULL_AREA; the scroll range is behaviour |
| `torchsnap-app/windows/launcher/gadget_view/view_session_tests/session_tests.rs:152` `placeholder_rows_stand_in_for_the_first_tree_until_it_arrives` | placeholder rows and one-row height (launcher-view-placeholders); replacement by the tree is behaviour |
| `torchsnap-app/windows/settings/install/tests.rs:139` `the_first_request_of_the_queue_is_reviewed` | review card drawn (settings-install-review-command-limits); "first of the queue" is behaviour |
| `torchsnap-app/windows/settings/install/tests.rs:279` `a_mixed_drop_is_rejected_with_a_banner_and_queues_nothing` | banner drawn; rejection and nothing queued are not |
| `torchsnap-app/windows/settings/install/tests.rs:515` `at_the_minimum_window_size_the_body_scrolls_and_the_buttons_stay_in_view` | card height at minimum window; the click that confirms is not |
| `torchsnap-app/windows/settings/page_view/tests.rs:706` `an_invalid_number_draft_shows_a_note_and_is_not_written` | note under the field (refused draft, no picture); not written is behaviour |
| `torchsnap-app/windows/settings/page_view/tests.rs:884` `stats_load_when_the_page_appears` | stats tree drawn (settings-stats); load call is not |
| `torchsnap-app/windows/settings/page_view/tests.rs:941` `a_failed_load_shows_inline_and_keeps_the_rows` | error under the section, rows stay (settings-stats); error value and call are not |
| `torchsnap-app/windows/settings/page_view/view_item_tests.rs:432` `a_view_the_gadget_does_not_have_says_so_under_the_item` | error line under the item; message text is a value |
| `torchsnap-app/windows/settings/pages/developer_tests.rs:342` `a_build_without_a_log_file_names_no_path_and_the_button_does_nothing` | path line shown without log file; button does nothing |
| `torchsnap-app/windows/settings/pages/gadget_tests.rs:194` `without_a_global_shortcut_the_page_copies_the_command_that_triggers_it` | copy button instead of recorder on a system without global shortcut; copied text is not |
| `torchsnap-app/windows/settings/pages/gadgets_tests.rs:797` `a_crashed_gadget_shows_its_cause_under_the_off_switch_and_no_retry` | crash card without Retry (settings-gadgets-crash); appearing with the switch is not |
| `torchsnap-app/windows/settings/pages/gadgets_tests.rs:825` `a_gadget_that_reported_a_problem_shows_a_card_without_retry` | problem card without Retry (settings-gadgets-problem); appearing/leaving is not |
| `torchsnap-app/windows/settings/pages/general_tests.rs:263` `a_refused_turn_on_goes_back_and_says_why` | launch error line; switch going back is not |
| `torchsnap-app/windows/settings/view_tests.rs:390` `the_page_of_a_crashed_gadget_says_why_it_was_turned_off_and_offers_no_retry` | crash banner without Retry (settings-gadget-page-crash); clearing is not |
| `torchsnap-app/windows/settings/view_tests.rs:417` `the_page_of_a_running_gadget_shows_the_problem_it_reported_and_offers_no_retry` | problem banner (settings-gadget-page-problem); clearing is not |
| `torchsnap-app/windows/settings/view_tests.rs:490` `the_page_of_a_gadget_lists_its_prefixes_and_marks_the_one_it_lost` | prefix list with conflict (settings-gadget-page-prefixes); emptying is not |
| `torchsnap-app/windows/settings/view_tests.rs:817` `a_failed_save_of_a_general_setting_shows_a_banner_with_the_cause` | save banner (settings-save-failed); message value is not |
| `torchsnap-app/windows/settings/view_tests.rs:833` `the_banner_sits_above_the_scrolling_page_and_stays_when_it_scrolls` | banner above the scroll area; staying while scrolled is not |
| `torchsnap-app/windows/settings/view_tests.rs:976` `a_window_opened_after_the_failure_shows_the_banner_at_once` | banner drawn (settings-save-failed); shown to a later window is not |
| `torchsnap-app/windows/settings/view_tests.rs:1195` `the_pages_thumb_stays_below_the_title_bar_and_above_the_rounded_corners` | thumb below the title bar at rest is in settings-general; at the end of the scroll is not |
| `torchsnap-app/windows/update/view_tests.rs:149` `each_phase_shows_its_title_and_buttons` | title drawn per phase (update-*); titles and button lists are values, Idle/Checking/UpToDate have no picture |
| `torchsnap-app/windows/update/view_tests.rs:208` `an_offer_lists_every_release_with_its_date_and_the_gadget_hint` | releases and hint drawn (update-available); counts and heading are values |
| `torchsnap-app/windows/update/view_tests.rs:231` `a_download_shows_a_percent_and_without_a_length_the_megabytes` | progress bar drawn (update-downloading); percent/MB text is a value |
| `torchsnap-app/windows/update/view_tests.rs:509` `a_copy_that_cannot_update_offers_the_download_and_the_reason` | no install button, reason shown; click opens URL |
| `torchsnap-app/windows/update/view_tests.rs:917` `the_window_has_its_size_and_the_notes_take_what_the_chrome_leaves` | notes area and buttons at default and minimum size; window size from the system |
| `torchsnap-app/windows/welcome/view_tests.rs:202` `it_opens_on_the_welcome_with_the_launcher_preview_and_no_way_back` | preview, dots, no back arrow (welcome-welcome); heading/page are values |
| `torchsnap-app/windows/welcome/view_tests.rs:267` `the_last_page_has_no_forward_button_and_shows_the_shortcut` | keys and link, no forward button (welcome-done); caps and spoken form are values |
| `torchsnap-app/windows/welcome/view_tests.rs:621` `without_a_login_item_the_third_page_holds_only_updates` | third page without login switch; heading and no platform call are not |
| `torchsnap-app/windows/welcome/view_tests.rs:673` `a_refused_login_change_shows_the_reason_on_the_choices_page` | error line (welcome-choices-login-error); wording and switch state are not |
| `torchsnap-ui/controls/confirm_button_tests.rs:29` `both_steps_take_the_height_of_their_buttons` | width at rest (confirm-button-default); armed state is not |
| `torchsnap-ui/controls/filter_pill_tests.rs:90` `only_a_tinted_pill_shows_a_dot_and_toggling_keeps_its_width` | on/off look (filter-pill-on/off); rule over the states is not |
| `torchsnap-ui/controls/filter_pill_tests.rs:109` `the_pill_takes_its_fixed_height_and_a_count_widens_it` | on/off look (filter-pill-on/off); rule over the states is not |
| `torchsnap-ui/controls/slider_tests.rs:321` `the_thumb_centre_is_where_the_value_sits` | end and middle positions are pictured (slider-at-minimum/default/at-maximum); position arithmetic is not |
| `torchsnap-ui/layout/card_tests.rs:14` `the_caller_sizes_the_card_and_its_children_fill_it` | caller width, children fill it (card-*); click is not |
| `torchsnap-ui/layout/hint_bar_tests.rs:468` `the_bar_is_one_line_high_whatever_the_hints_and_the_width` | one line at 420 and 480 (hint-bar-*); 300 and 120 are not |
| `torchsnap-ui/layout/window_chrome/client_frame_tests.rs:33` `a_free_frame_leaves_the_margin_on_every_side` | margins (window-chrome-client-titled); resize grips and client inset are not |
| `torchsnap-ui/layout/window_chrome/client_frame_tests.rs:73` `the_system_frame_takes_no_margin` | no margin (window-chrome-titled); client inset is not |
| `torchsnap-ui/primitive/tests.rs:2593` `a_failed_picture_keeps_the_placeholder_still_from_the_first_frame` | failed placeholder pictured (primitives-pictures-that-do-not-come); unchanged after the wait is not |
| `torchsnap-ui/primitive/tests.rs:2639` `a_failed_picture_icon_keeps_the_placeholder_still_in_its_box` | failed placeholder pictured (primitives-pictures-that-do-not-come); unchanged after the wait is not |

## Class D: by theme (582)

Themes are assigned by keywords in the test body, first match wins, so the split is rough.

| Theme | Tests |
|---|---|
| Values handed on, state, rules across controls, other (includes the few static colour checks) | 141 |
| Clicks, hover, drag, hit areas | 135 |
| Keyboard, focus and tab order | 120 |
| Scrolling behaviour (wheel, drag, scroll into view) | 84 |
| Geometry arithmetic on values, no window | 48 |
| Time and animation | 34 |
| Focus rings (where the ring is, clipping, paint order) | 17 |
| Accessibility tree | 3 |

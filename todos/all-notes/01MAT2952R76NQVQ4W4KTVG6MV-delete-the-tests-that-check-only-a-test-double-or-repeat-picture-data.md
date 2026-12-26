---
title: "Delete the tests that check only a test double or repeat picture data"
kind: refactor
component: ui
origin: review
tags: [cleanup, testing]
---
# Delete the tests that check only a test double or repeat picture data

From the cleanup review of 2026-12-26, found by one reviewer and checked test by test. Read in the code, not tried. `AGENTS.md` gives a test double tests only for rules it takes over from the real code.

## Delete, no counterpart needed

`crates/torchsnap-gadget-host/src/tests.rs`:

- `default_search_returns_none`, `search_returns_configured_response`, `default_prefixes_are_empty`, `configured_prefixes_returned`: `MockGadget` overrides these methods, so no trait default is under test.
- `mock_execute_returns_default_nothing`, `mock_execute_returns_configured_response`: set a field and read it. The comment about an `AppHandle` names a type that no longer exists. Execution through the host is tested in `host_services_tests.rs`.
- `slot_aggregation_produces_expected_source_map`: rebuilds the body of `GadgetHost::gadget_sources` in the test and asserts on its own copy. `gadget_loader_tests.rs` calls the real method.

`crates/torchsnap-app/src/windows/launcher/screenshots/docs_gallery_tests.rs`:

- `the_rows_backend_answers_every_query_with_its_rows`, `the_rows_backend_serves_the_icon_pictures_of_its_table`, `the_rows_backend_serves_no_picture_for_an_icon_outside_its_table`, `the_rows_backend_routes_every_query_to_the_plain_launcher`: `RowsBackend` returns what the scene chose.
- `the_calculator_histories_ages_grow_along_the_order_the_view_ranks_them_in`: `the_calculator_history_is_made_by_the_gadget_and_dated_back` compares the records in date order, which fails too (only where the calculator has a build).
- `the_clipboard_history_is_newest_first`, `the_clipboard_picture_holds_an_image_a_link_a_colour_and_a_snippet_of_code`, `the_picture_of_the_clipboard_image_is_a_png_of_the_size_the_detail_names`: repeat the fixture; a slip shows in the picture.
- `the_dictionary_scene_types_the_prefix_of_the_gadget_and_its_query`, `the_showcase_dictionary_scene_types_the_prefix_of_the_gadget_and_its_query`: compare two constants with themselves.

## Replace first

- `each_website_picture_shows_the_snappy_and_query_of_the_picture_it_replaces` copies the constants of `docs_gallery/web.rs`, but it also loads each scene's figure, which catches a mascot variant that the export renamed. Replace it with a test that loads the three figures.

## Keep

- `every_earlier_calculation_of_the_calculator_picture_matches_the_typed_expression`: an entry that stops matching leaves the picture a row short, which is easy to miss.
- `the_pictures_ages_list_as_minutes_so_the_hour_of_the_day_cannot_change_them`: one render cannot show that another hour gives other text.
- `the_calculator_history_is_made_by_the_gadget_and_dated_back`, `the_calculator_picture_shows_the_calculators_own_result`, `the_bangs_picture_opens_crates_io_above_the_settings_panes_of_the_earlier_picture`: run the real gadgets.
- The two `..._is_a_view_the_host_accepts` tests, the "scene fails naming it" tests, the figure, matte, frame and shadow tests.
- `slot_preserves_every_source_kind_variant`: goes through `GadgetSlot::new`.

About 18 tests and 250 lines go.

Against it: the data tests fail before someone renders and publishes a picture.

Effort: small.

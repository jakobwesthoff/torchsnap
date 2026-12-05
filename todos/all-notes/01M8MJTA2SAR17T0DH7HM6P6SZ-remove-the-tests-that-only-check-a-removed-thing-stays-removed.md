---
title: "Remove the tests that only check a removed thing stays removed"
kind: refactor
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, migration]
---
# Remove the tests that only check a removed thing stays removed

Each step of the rewrite left a test behind that scans the repository for the names it had just deleted: removed WIT interfaces, Tauri and bun, a retired tool, one type name, one font name. They pass for ever unless somebody types the old name again, and most of what they scan would not compile with the old name anyway. Three places hold about 25 such tests with their lists and scanners.

## Finding

Rust, `crates/torchsnap-gadget-runtime/src/interface_gate_tests.rs`:

- `no_gadget_or_fixture_source_names_a_removed_interface` (line 587): walks every `.rs` file under `gadgets/` and the fixtures and searches each for 31 strings such as `gadget::types`, `SearchGuest`, `fetch_async`, `start_http`, `filesystem::read_file`. Those are module paths and functions of bindings that no longer exist, so a source that named one would fail to compile in `just build-gadgets` or `just test-gadgets`.
- `no_wit_file_declares_a_removed_interface` (557) with `REMOVED_INTERFACES` (six names), and `the_wit_declares_none_of_the_removed_request_calls_and_no_lookup_mode` (828): string searches in the WIT files for nine removed names. The WIT is one reviewed file; the API check in `crates/torchsnap-core/tests/api_compatibility` reports any interface or function that comes back as an addition.
- `the_gate_refuses_an_import_of_the_removed_types_interface` (534) and `the_type_only_interfaces_of_the_requests_are_unknown_to_the_gate` (820): the gate classifies by a list of known names, and another test already shows an unknown name is `Import::Unknown`.

Rust, `crates/torchsnap-architecture/tests/architecture/bans.rs`:

- `no_selectable_text_type_exists` with the visitor `SelectableTextDefinitions` (about 50 lines) and two planted tests: bans one type name in every crate.
- `no_source_names_a_system_font` with `SystemFontNames` and one planted test: bans the string `"Menlo"`. The Linux harness already builds its text system `new_without_system_fonts`, and a screenshot would change if a system font came back.
- `no_gpui_crate_orders_a_window_out` with `OrderOutNames` and one planted test: bans the identifier `orderOut`.
- `dependencies.rs` names `tauri*` in 13 ban lists, and `docs/development.md` repeats it in every table row. No crate named `tauri` is in the workspace any more; the one hit in `Cargo.lock` is `tauri-winrt-notification`, which the file itself excuses.

Python, `tools/tests/`:

- `test_cutover_recipes.py`: `NoDeletedToolingTest` (no recipe names tauri, bun, `src-tauri`, `node_modules`; no tool has a bun shebang), `RemovedToolsTest` (a deleted script is gone, an ADR does not name it), `CleanTest.test_it_leaves_no_frontend_outputs`, `AssetsRecipesTest.test_no_recipe_refers_to_the_removed_icon_pipeline`, `BenchmarkToolsTest` (five tests that `tools/bench-memory`, `bench-speed` and `memsnap` do not contain "tauri", "hello-world", "webkit"), `CiWorkflowTest.test_there_is_no_bun_and_no_tauri`, `DoctorTest.test_it_checks_no_deleted_tool`.
- `test_release_recipe.py::RecipeTextTest.test_no_recipe_reads_the_removed_tauri_files`, `test_gadget_recipes.py::test_no_recipe_uses_zip_or_the_retired_stamp_tool`, `test_toml_get.py::test_the_tool_needs_no_bun`, `test_timezone_coords.py::test_the_tool_needs_no_bun`.

One of the same kind in the app: `windows::settings::pages::general::tests::the_page_no_longer_has_the_developer_switches` asserts that two element ids the page never builds are absent.

## Why it is worth less than it costs

The case each serves is one person bringing a deleted name back by accident. For Rust paths the compiler stops that. For recipes and tools the call of a missing program fails the first time the recipe runs. For the font and the type name the test stands in for a review comment. The lists only grow: each removal adds names, nobody ever takes one off, and a reader has to learn what `SelectableText` or `verify-bundle-plist` once was to understand why a test mentions it. A legitimate reuse of a name (an SDK function called `start_http` in a later API) fails a test whose message says "removed".

## Proposal

Delete the listed tests with their lists and visitors. Keep what checks a live rule:

- `the_wire_crates_flatten_no_serde_field`, the MPL header check and the terminal-print check in `bans.rs` are rules about code that could be written tomorrow, and stay. The print rule could move to `clippy::print_stdout`, `print_stderr` and `dbg_macro` in `[workspace.lints.clippy]`, which is the same ban without a scanner; the app's `clippy.toml` already bans the three macros for its own crate.
- `every_import_of_the_world_is_classified` and the fixture import checks in `interface_gate_tests.rs` stay.
- If the `orderOut` ban guards a bug that can come back (hiding a window behind GPUI's back), keep that one and say so in its comment; its doc names the reason, the other two name only the thing.

Take `tauri*` out of the ban lists and the table in `docs/development.md`.

What would be lost: a guard against the string `"Menlo"` and the type name returning. Nothing that a compile error, a failing recipe or a changed screenshot does not also show.

## Effort and risk

Small. About 25 tests, three visitors and four lists go; no product code. Run the architecture tests and `just test-tools` after it.

## To assess

- Which of `orderOut`, `SelectableText` and `Menlo` stands for a rule that still matters, as opposed to a clean-up that is finished? The ADRs that introduced them say.
- Should the print ban become workspace clippy lints in the same step?

Found by Fable in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small. Holds as written.
- Keep the `orderOut` ban with its reason in the comment; drop `Menlo` and `SelectableText`. The print rule goes to clippy lints by 01M8MKS3TW. Do in one commit with 01M8MJVCWR and the test part of 01M8MK2PMP, which all edit `test_cutover_recipes.py`.

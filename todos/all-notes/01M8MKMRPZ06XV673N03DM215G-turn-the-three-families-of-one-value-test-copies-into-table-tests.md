---
title: "Turn the three families of one-value test copies into table tests"
kind: refactor
component: backend
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, simplification]
---
# Turn the three families of one-value test copies into table tests

A scan of the 8205 test names of the root workspace's gate run for families of tests that differ only in their last words found few: the suite is not full of copies. Three families are clear cases, where 6 to 10 tests repeat the same body around one changed value. Each can be one test over a list that reports every failing case, and in one of them the list also shows which cases one source checks and the other does not.

## Finding

The scan grouped test names by crate, module and all but the last two words, over `logs/20261129T200459-ar-lead.log` in the Linux logbook; families of four or more:

- `crates/torchsnap-storage/src/guest_sql/overrides_on_a_connection_tests.rs`: `a_default_cannot_reach_sqlite_rename_column`, `_rename_table`, `_rename_test`, `_drop_column`, `_rename_quotefix`, `_drop_constraint`, `_fail`, `_add_constraint`, `_find_constraint` and `a_default_cannot_make_sqlite_drop_column_read_past_the_schemas` (from line 263). Each opens a temporary directory, calls `open_with_default_written_before(&dir, "<function call>")` and `assert_schema_names(.., "<function name>")`. Only the SQL text and the name change.
- `crates/torchsnap-gadget-services/src/gadget_source/source_tests.rs`: `file_exists_rejects_traversal_path`, `_absolute_path`, `_backslash_path`, `_empty_path`, `_nul_byte_path`, `_windows_drive_letter` for `DirectorySource`, and `archive_file_exists_rejects_traversal_path`, `_absolute_path`, `_backslash_path`, `_empty_path` for `ArchiveSource`. Each builds a gadget, calls `file_exists(<bad path>)` and checks that the error text contains one word. The archive side lacks the NUL-byte and drive-letter cases, which a shared list would either add or make visible as a choice.
- `crates/torchsnap-gadget-host/src/page_error_texts.rs`: the `a_blank_*` tests (eleven on 2026-12-05, seven when scanned); covered by todo `01M8MKAJGPFKR60YM4NF2A9XWR`, which moves the whole file into one table.

Others the scan found are not copies: `torchsnap-updates` `extract::tests::rejects_*` (20 tests) build a different archive each, and `caps::tests::cap_request_*` in `torchsnap-gadget-services` is covered by todo `01M8MKJ65SD3QZZP9EVEYTGQ4H`.

## Why it is worth less than it costs

Each copy costs 8 to 12 lines and a test process under nextest. The real cost is in review and change: a new SQLite internal function or a new bad-path class is one more copied test, and a missing case on one side of the source pair does not stand out.

## Proposal

- `overrides_on_a_connection_tests.rs`: one test over `[(sql, name)]`, collecting failures and asserting the collection is empty, so one run names every function that got through.
- `source_tests.rs`: one list of `(bad path, expected word)` run against both sources, in one test per source. Decide for the two missing archive cases whether the archive refuses them (then they join the list) or cannot meet them (then the list says so).

What would be lost: one test name per case in nextest's output. The failure message of the table names the case instead.

## Effort and risk

Small. Test code only, two files. The security cases stay, only their shape changes; check that each case still fails when its refusal is removed (plant one).

## To assess

- Does Jakob prefer one function per case for security refusals, for the name in the test list? The current files chose that on purpose or by habit; the history does not say.

Found by Opus in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- The storage family is larger than listed (four more `a_default_cannot_reach_*` tests of the same shape). The third family is covered by 01M8MKAJGP. For the archive source, decide the NUL-byte and drive-letter cases explicitly, as the todo says.

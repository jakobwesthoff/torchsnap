---
title: "Check the gadget SQL rules from one case list that the host and the SDK fake both run"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, simplification]
---
# Check the gadget SQL rules from one case list that the host and the SDK fake both run

The rules a gadget's SQLite connection runs under (refused pragmas and functions, `ATTACH`, `dbstat`, case-sensitive `LIKE`, the limits on columns, arguments, instructions, SQL length and trigger depth, the functions that stay allowed) are tested at least twice: in `torchsnap-storage` against the host's connection, and in the SDK's `testing` module against the fake connection gadget tests use. Both connections are assembled from the same `torchsnap-gadget-sql` pieces, each in its own code. One list of statements with their expected outcome, kept in `torchsnap-gadget-sql` and run by a test on each side, would replace the pairs and would also catch the one thing the pairs exist for: the two assemblies drifting apart. The repository already has this shape for the kit's tab stops (`ui-kit/src/stops_cases.json`).

## Finding

The SDK fake: `gadgets/gadget-sdk/src/testing/host.rs`, `shared_connection` (about line 920) opens an in-memory connection and applies `torchsnap_gadget_sql::confine::confine_connection`, `limits::value_limits(MAX_SQL_RESULT_BYTES)`, `size::bound(DEFAULT_DATABASE_BYTES)` and `torchsnap_gadget_sql::restrict`. The host: `crates/torchsnap-storage/src/sql_storage.rs` (about line 660) and `guest_sql/` apply `configure_connection`, `confine_connection` and the guest statement rules in their own sequence.

`gadgets/gadget-sdk/src/testing/tests.rs`, lines 379 to 1290: 45 tests of the fake's SQL, most of them one rule each. Pairs with a host test of the same rule (by name):

| SDK fake (`testing/tests.rs`) | Host (`crates/torchsnap-storage/src/`) |
| --- | --- |
| `a_statement_of_more_than_2000_columns_is_refused` | `sql_storage_tests.rs`: `a_gadget_statement_holds_2000_columns_and_refuses_more`; `guest_sql/tests.rs`: `a_table_of_2000_columns_opens_and_a_statement_selects_them` |
| `a_process_wide_pragma_is_refused` | `sql_storage_tests.rs`: `reading_a_process_wide_pragma_is_denied`, `..._through_its_table_function_is_denied` |
| `recursive_triggers_can_be_turned_on` | `guest_sql/tests.rs`: `a_gadget_turns_recursive_triggers_on`, `a_gadget_connection_reads_recursive_triggers` |
| `the_dbstat_table_is_refused` | `guest_sql/tests.rs`: `a_gadget_statement_refuses_reading_dbstat`, `..._a_table_of_the_dbstat_module` |
| `json_patch_json_pretty_and_unhex_run` | `guest_sql/tests.rs`: `a_gadget_statement_runs_json_patch_json_pretty_and_unhex` |
| `case_sensitive_like_is_refused` | `guest_sql/tests.rs`: `a_gadget_connection_refuses_case_sensitive_like` |
| `rtreecheck_runs` | `guest_sql/tests.rs`: `a_gadget_runs_rtreecheck` |
| `quick_check_and_integrity_check_run` | `guest_sql/tests.rs`: `a_gadget_runs_quick_check_over_a_table_and_the_whole_database` |
| `a_statement_of_more_than_16_384_instructions_is_too_large` | `guest_sql/tests.rs`: `a_statement_below_16_384_instructions_runs_and_one_past_them_is_refused` |

Further SDK tests without a host twin by name (`attach_is_refused`, `a_function_takes_at_most_127_arguments`, `a_statement_takes_at_most_one_mib_of_sql`, `triggers_fire_each_other_at_most_16_deep`, `a_pragma_the_host_refuses_is_refused`, `a_function_the_host_refuses_is_refused`) check rules that `torchsnap-gadget-sql` defines and that its own 93 tests (`gadgets/gadget-sql/src/**/tests.rs`) partly cover as well.

## Why it is worth less than it costs

The case both sides serve is real: a gadget author's test must refuse what the host refuses, or the author ships a gadget that fails only in the app. But two hand-written test sets do not check that the two agree; they check each side against what the test author remembered, and a rule added on one side gets a test there and none on the other. The cost is 45 SDK tests plus their host-side twins (at least the 13 in the table), edited in two workspaces when a rule changes.

## Proposal

1. A case file in `torchsnap-gadget-sql` (for example `src/conformance_cases.json`): per case the schema to set up, the statement, and the expected outcome (`runs`, `refused`, `too-large`, with the host's error text where the text matters).
2. One test in `torchsnap-storage` that runs every case on a gadget connection as the host opens it, and one in `gadget-sdk`'s `testing` that runs every case on `shared_connection`. Both read the file with `include_str!`, as `primitive_check_tests.rs` reads `stops_cases.json`.
3. Delete the per-rule tests on both sides that the file covers. Keep the tests that need more than a statement: migrations, the size bound with a real file, the deadline and abandonment tests of `guest_sql`, the fake's per-thread state.

A step further, outside this focus: one `torchsnap_gadget_sql` function that applies the whole rule set to a connection, called by both the host and the fake, so the assembly itself exists once.

What would be lost: the descriptive test names per rule; the case file carries a short name per case instead.

## Effort and risk

Medium: a case format, two runners, about 20 cases to start from the pairs above, and the deletions. No product code changes for steps 1 to 3. Both workspaces' tests must pass, and a case that passes on one side and fails on the other is then a found drift, not a test bug.

## To assess

- Does the SDK fake knowingly differ from the host anywhere (in-memory database, no worker thread)? Those cases would need an expected outcome per side or stay out of the file.
- Is the one-function assembly wanted, or is a shared case list enough to keep the two in line?

## Also found by Fable

I found the same pairs independently (the `guest_sql/tests.rs` twins of `case_sensitive_like_is_refused`, `rtreecheck_runs`, `json_patch_json_pretty_and_unhex_run`, `quick_check_and_integrity_check_run`, `recursive_triggers_can_be_turned_on`, `many_statements_in_one_call_are_refused_and_the_connection_goes_on`). I weigh the proposal the other way round: the step Opus puts "outside this focus" is the one that removes the duplication, and the case file is the fallback.

The rules are tested twice because they are assembled twice. `torchsnap-gadget-sql/src/policy` has 2 tests and `limits` 4, while the two assemblies above it carry about 45 and well over 50 rule tests. If one function in `torchsnap-gadget-sql` applied the whole rule set to a connection, each rule would be tested once, in the crate that owns it, against a connection that function prepared. Each side then needs one test that shows it calls the function (one refused statement is enough), and its own tests for what it adds: deadlines, abandonment and the real file on the host, per-thread state on the fake. No case format, no second runner, and no way for the two sides to differ.

A shared case list run on both sides keeps both assemblies and both test runs, and turns the per-rule names into data. It is the right answer only if the two assemblies must stay apart for a reason the code shows; the first "To assess" question asks for exactly that reason.

Found by Opus in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Both views agree on the facts and differ on the cure.
- Fable's view is stronger: one `torchsnap_gadget_sql` function that applies the whole rule set, called by host and fake, removes the duplication at its source; each side then tests only what it adds. The shared case list is the fallback if the code shows a reason the two assemblies must differ (the in-memory fake, the worker thread). Check that first.

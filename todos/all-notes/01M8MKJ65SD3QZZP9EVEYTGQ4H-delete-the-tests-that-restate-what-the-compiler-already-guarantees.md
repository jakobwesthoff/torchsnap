---
title: "Delete the tests that restate what the compiler already guarantees"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing]
---
# Delete the tests that restate what the compiler already guarantees

Two small groups of tests cannot fail unless the language breaks. In `torchsnap-caps`, ten tests build a struct literal or call a constructor and assert that its fields hold what was just written into them. In the gadget SDK, nine tests list every case of an error enum twice to show that a macro maps each case to the case of the same name, which the macro does by using one identifier for both sides. One more test is gated so that no test run ever compiles it.

## Finding

`crates/torchsnap-caps/src/`, tests that predate the rewrite's style (they sit at the top of each file under `// ───` rulers):

- `http_tests.rs`: `http_permissions_stores_origins` (line 146), `http_permissions_empty_origins` (156), `http_permissions_wildcard_origin` (165): each writes `HttpPermissions { origins: vec![...], .. }` and asserts `perms.origins[0]` or `.is_empty()`. `new_creates_with_origins` (176) asserts the constructor kept its argument.
- `command_tests.rs`: `command_permissions_stores_rules` (27), `command_permissions_empty_rules` (44).
- `filesystem_tests.rs`: `filesystem_permissions_stores_patterns` (30), `filesystem_permissions_empty_patterns` (38).
- `sql_storage_tests.rs`: `sql_storage_config_stores_migrations` (30), `sql_storage_config_empty_migrations` (40).
- Same kind next door: `crates/torchsnap-network/src/http_tests.rs`, `new_creates_client_with_defaults` asserts two fields equal the two constants the constructor assigns.

`gadgets/gadget-sdk/src/`, one test per module that uses `wit_error!`:

- `each_case_of_the_host_error_arrives_as_its_own` in `assets_tests.rs`, `clipboard_tests.rs`, `filesystem_tests.rs`, `opener_tests.rs`, `path_resolver_tests.rs`, and `every_case_of_the_host_error_arrives_as_its_own_and_goes_back` in `command_tests.rs`, `http_tests.rs`, `sql_storage_tests.rs`, `website_metadata_tests.rs`. Each is 10 to 29 lines of pairs such as `(wit::HttpError::Timeout, HttpError::Timeout)`.
- The macro (`wit_error.rs`, line 54) generates both `From` impls from one list: `wit_case!(... $wit $case ...) => Self::$case`. A case cannot map to another case, and a case missing on either side is a compile error in the exhaustive `match`. `wit_error_tests.rs` tests the macro itself on a sample enum, both directions.

`crates/torchsnap-platform/src/macos/resources_tests.rs`, line 154: `#[cfg(not(debug_assertions))] #[test] fn a_release_build_has_no_checkout_place`. Tests build in the debug profile in every recipe, so this one is never compiled.

## Why it is worth less than it costs

None of these can fail for a reason a person would cause. The caps tests date from the first capability code and survived as file headers; the SDK ones were copied with each new host service. They cost little to run. They cost a reader the question of what they protect, and each new host service copies the pattern again.

## Proposal

Delete the eleven literal tests, the nine per-module case tests and the release-only test. Keep `wit_error_tests.rs`, and keep the per-module tests that check a `Display` text (`the_error_names_its_case`), since the texts are written by hand.

What would be lost: if somebody replaced `wit_error!` in one module by hand-written `From` impls, that module would have no case test. The compiler still checks exhaustiveness; a swapped pair of cases with equal payload types would go unseen. That is the one real case, and it only exists once the macro is no longer used.

## Effort and risk

Small. Twenty-one tests in fourteen files, no product code.

## To assess

- Keep one of the nine SDK tests as the example of how to test a hand-written mirror, or is `wit_error_tests.rs` enough?

Found by Fable in the review of 2026-11-29 (tests).

## Also found by Opus

I was about to file the same finding for `torchsnap-caps`. Sites the list above misses, in the same crate:

- `crates/torchsnap-caps/src/tests.rs`: `cap_request_opener_variant` (line 49), `cap_request_http_variant` (68), `cap_request_filesystem_variant` (84), `cap_request_command_variant` (99), `cap_request_sql_storage_variant` (112). Each builds `CapRequest::<Variant> { .. }` and matches the same variant back out. `cap_request_unit_variants` (129) puts six unit variants in a `vec!` and asserts `variants.len() == 6`.
- `crates/torchsnap-caps/src/conversions_tests.rs` (214 lines, 16 tests) tests the `From` impls of `conversions.rs`, which copy fields one to one. The `*_empty_*` cases (`into_opener_permissions_empty_schemes`, `into_http_permissions_wildcard`, `into_filesystem_permissions_empty`, `into_command_permissions_empty_rules`, `into_sql_storage_config_empty_migrations`) repeat the mapping test with an empty list. The five `into_cap_request_produces_*_variant` tests repeat the mapping once more through the `CapRequest` impl, which calls the first `From`. One mapping test per conversion that sets every field is enough; the one with logic, `into_filesystem_permissions_maps_read_to_read_patterns` (a renamed field), stays.

Keep `cap_request_is_send_and_sync` (line 142): it is a static check that fails to compile when a field that is not `Send` or `Sync` is added, so it is not a restatement.

Found by Opus in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small. Both reviewers' lists hold; keep `cap_request_is_send_and_sync` and the `Display` text tests.
- `a_release_build_has_no_checkout_place` also goes with 01M8MK7G03; do whichever lands first.

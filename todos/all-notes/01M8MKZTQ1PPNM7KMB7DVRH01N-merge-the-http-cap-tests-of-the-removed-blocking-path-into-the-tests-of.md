---
title: "Merge the HTTP cap tests of the removed blocking path into the tests of the one request path"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, simplification]
---
# Merge the HTTP cap tests of the removed blocking path into the tests of the one request path

`HttpCap` has one way to run a request, `start`, which returns a future. Its tests still come in two sets from the time it had two: the older tests run through a test-only trait `FetchForTests::fetch` that blocks on `start`, and a section headed "The awaited twin" (added with commit `a32ddd1aa`, "Add an awaiting twin of the HTTP request path") tests the same `start` by awaiting it. Since the blocking path left the product, the two sets check one path twice: the response cap, the guest's limit, invalid URLs and methods, and the timeouts.

## Finding

`crates/torchsnap-gadget-services/src/caps/http_tests.rs` (1679 lines, 79 tests on 2026-12-05):

- Lines 7 to 16: `trait FetchForTests { fn fetch(..) }`, implemented as `self.start(request)?` followed by `block_on`. `rg 'fn fetch' crates/torchsnap-gadget-services/src/caps` finds it only there; the runtime's host calls `http.start(native)` (`crates/torchsnap-gadget-runtime/src/runtime/host/http.rs`, line 55).
- The response cap, tested five times over the same path, four of them sending 16 MiB through `httpmock`:
  - through `fetch`: `max_body_bytes_limits_response` (line 286), `a_body_over_the_cap_is_refused_without_a_guest_limit` (356), `a_guest_limit_above_the_cap_does_not_raise_it` (362), `a_body_at_the_cap_is_delivered` (368);
  - awaited: `an_awaited_body_over_the_cap_is_an_error` (652) and `a_guest_limit_lowers_the_awaited_cap_and_cannot_raise_it` (660), which repeats all three cases above in one test;
  - and the pure function: `a_guest_limit_only_lowers_the_response_cap` (316), a table over `effective_max_body`.
- Invalid input: `unparseable_url_returns_invalid_url` (86) and `an_unparseable_url_reaches_the_guest_with_the_parse_error_and_keeps_it` (488) both call `check_origin` with `"not-a-url"`; `other_invalid_method` (128) and `an_invalid_method_reaches_the_guest_as_other_and_keeps_the_cause` (504) both call `to_reqwest_method` with `"BAD METHOD"`; `an_invalid_method_and_an_invalid_url_are_start_errors` (617) checks both through `start`.
- Timeouts: `timeout_ms_causes_timeout_error_on_slow_server` (255, a guest timeout through `fetch`) and `an_awaited_request_without_a_guest_timeout_uses_the_awaited_default` (712).
- `the_response_cap_is_16_mib` (331) asserts the constant's value.

## Why it is worth less than it costs

The case the twin served, two request paths that might drift, is gone with the blocking path. The duplicates are cheap to run (the 16 MiB tests take 30 to 76 ms each in the gate log of 2026-11-29 20:04), but they make the file read as if two paths existed, and a change of the cap's rule is edited in both sets.

## Proposal

Keep one set, awaited, since that is how the product calls `start`:

- the cap: `a_guest_limit_only_lowers_the_response_cap` for the arithmetic, and `a_guest_limit_lowers_the_awaited_cap_and_cannot_raise_it` for the wire; delete `max_body_bytes_limits_response`, `a_body_over_the_cap_is_refused_without_a_guest_limit`, `a_guest_limit_above_the_cap_does_not_raise_it`, `a_body_at_the_cap_is_delivered`, `an_awaited_body_over_the_cap_is_an_error` (its error kind check can move into the kept test);
- invalid input: keep the two tests that check the cause and the guest message, delete `unparseable_url_returns_invalid_url` and `other_invalid_method`;
- `the_response_cap_is_16_mib`: delete, the constant is its own statement;
- move the remaining `fetch` users (the redirect and rebinding tests) to awaiting `start` in an async test, and delete `FetchForTests`. Rename the "awaited twin" section, since it is then the only one.

What would be lost: nothing checked. Each rule keeps one test on the path the product uses.

## Effort and risk

Small to medium: about eight tests deleted, and the tests still on `fetch` (there are many: the redirect, rebinding and private-address tests) converted to `async` with `.await`, which is mechanical. This is security code; keep every refusal case, change only their shape.

## To assess

- Is the blocking helper wanted on purpose, so the redirect and rebinding tests stay synchronous and short? If so, keep `FetchForTests` and delete only the duplicate cap and input tests.

Found by Opus in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small to medium. Security code: keep every refusal case, change only the shape.
- Holds (77 tests). The over-cap error-kind check lives only in the test at line 682; move it into the kept test.

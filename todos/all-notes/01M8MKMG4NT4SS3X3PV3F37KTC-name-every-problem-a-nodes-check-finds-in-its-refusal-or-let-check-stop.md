---
title: "Name every problem a node's check finds in its refusal, or let check stop at the first"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, error-handling]
---
# Name every problem a node's check finds in its refusal, or let check stop at the first

`PrimitiveProps::check` collects every out-of-bounds value of a node in
a `Report`, and the host, its only product caller, reads the first
problem and drops the rest. So the type serves the tests, which pin
several problems in one call, while an author who got three values wrong
learns of one per round trip. Either the refusal names them all, which
is what the `Report` was built for, or `check` returns the first problem
and the `Report` type goes.

## Finding

- `gadgets/ui-kit/src/check.rs` (`Problem` at line 39, `Report` at 46): `Problem`, `Report`
  with `problem`, `problems`, `into_problems`, `is_empty` and the
  helpers `size`, `space`, `points`, `fraction`, `within`, ...
- The one product caller: `gadgets/gadget-ui-host/src/primitive_check.rs`
  line 306 (`node.check`) and 307, `report.into_problems().into_iter().next()`, turned
  into one `RefusalKind::BadValue` with `field: message`.
- `rg 'Report::new\(\)|\.check\(&mut|into_problems'` outside tests finds
  only that site. The tests read the whole list:
  `gadgets/ui-kit/src/wire_tests.rs` lines 491 to 503 (`problems`,
  `fields`), for example line 680 `assert_eq!(fields(&grid),
  ["min_cell_width", "aspect"])`.

## Why it is worth less than it costs

The case served by collecting: one test call that pins several problems.
The product throws that away. The refusal is the author's only message,
and naming all problems of the node costs one `join`.

## Proposal

- Preferred: keep `Report` and write every problem of the node into the
  refusal's detail (`path: field: message; field: message`), capped at a
  few so a pathological node does not write a page. One line changes in
  `primitive_check.rs`, plus a test.
- Alternative: `check(&self) -> Result<(), Problem>` returning the first
  problem; `Report` goes, the helpers return `Result` and use `?`, and
  the tests that pin two problems split into two.

## Effort and risk

Small. Check the SDK and the native gadgets' logs that print the
refusal detail, and the detail length the console keeps.

## To assess

- Does a longer refusal detail fit what the footer and the console show?

Found by Opus in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do, with the preferred variant (name every problem, capped at a few). Effort: small.

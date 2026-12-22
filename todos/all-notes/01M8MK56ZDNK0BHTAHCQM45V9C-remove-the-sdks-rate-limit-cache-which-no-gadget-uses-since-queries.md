---
title: "Remove the SDK's rate-limit cache, which no gadget uses since queries stopped fetching"
kind: refactor
component: gadget-sdk
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, api-design]
---
# Remove the SDK's rate-limit cache, which no gadget uses since queries stopped fetching

`torchsnap_gadget_sdk::cache::RateLimitCache` was written for the model in which the launcher called a gadget's `query()` on every keystroke and the gadget fetched inside that call. Since the 0.12 model a gadget starts requests outside its calls and answers queries from its state, and no gadget in the repository constructs the cache. It is still a public module of the SDK, in the prelude's list and in the developer guide.

## Finding

- `gadgets/gadget-sdk/src/cache.rs` (105 lines) with `cache_tests.rs`: its module doc explains itself by "the launcher invokes a gadget's `query()` synchronously on every keystroke. Repeating an expensive fetch on each call is wasteful".
- Users among the gadgets (`rg 'RateLimitCache|cache::' gadgets/<each gadget>`): only `gadgets/app-torchsnap-zerotier/src/lib.rs:37`, which imports the constant `DEFAULT_TTL` and compares an age against it (line 104). Nobody uses the type.
- No author doc names the module: the docs site's gadget pages do not mention it.
- The same old wording survives in `gadgets/gadget-sdk/src/website_metadata.rs:164` ("per-keystroke `query()`, where a network round-trip is unacceptable").

## Why it is worth less than it costs

Nothing is released that authors build on, and the one in-repo user needs a one-second constant. A public SDK type is a promise once 1.0 comes (`Make both gadget packages 1.0.0 with the additive-only promise`); this one would be promised without a known use, and it invites the pattern the new model replaced (fetching inside a query).

## Proposal

Delete the module, its tests and its paragraph in the guide. ZeroTier gets a constant of its own for the age after which it refreshes its networks. Reword the comment in `website_metadata.rs`.

What would be lost: a helper an author could write in fifteen lines.

## Effort and risk

Small. The API snapshot in `gadgets/released-api/` is about the WIT, not the Rust SDK, so it should not change; check.

## To assess

- Are there other SDK helpers written for the per-keystroke model that the 0.12 model made pointless? I found none in `gadget-sdk/src/` beyond this module and the one comment, but did not read the SDK's `testing` module in full.

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Holds. zerotier's tests use `DEFAULT_TTL` in six places, and ADR 0022 and `docs/research/native-keep-awake.md` name the type; adjust those.

## Found in the check of 2026-11-29 (verify batch 02)

`gadgets/app-torchsnap-zerotier/src/tests.rs` uses `DEFAULT_TTL` in 6 places, and ADR 0022 and `docs/research/native-keep-awake.md` name the type too.

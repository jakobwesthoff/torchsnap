---
title: "Give a shared prefix to the gadget loaded first instead of the one that started first"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification]
---
# Give a shared prefix to the gadget loaded first instead of the one that started first

Found in the simplification review of 2026-11-29. When two running gadgets claim the same prefix and neither ships with the app, the host gives the prefix to the one that started first. Tracking that order takes a process-wide counter, two atomics per slot and a reservation step at launch, so that the order does not depend on which `enable()` returns first. A fixed rank (bundled first, then the loader's order) would decide the same tie without any runtime state.

## Finding

- `crates/torchsnap-gadget-host/src/lib.rs`: `static NEXT_START` (around line 468), `GadgetSlot::start_order` and `GadgetSlot::launch_rank` (around 516-522), `GadgetSlot::note_start` (646-663, the rank half of it), `GadgetSlot::reserve_launch_rank` (703-706), its call in `start_gadgets` (around 1728), and the `rank` closure of `prefix_owners` (around 2992-3000), which already falls back to slot `index` as the third key.
- Documented as a rule in ADR 0044 (run a gadget's calls on a lane), "Prefixes": "a bundled gadget owns it, else the one that started first ... At launch gadgets rank by the order the loader listed them, and a gadget turned on later ranks after every running one"), https://docs.torchsnap.app/development/search/#prefix-routing, `docs/gadget-host.md` ("Where a query goes") and the doc comment of `PrefixClaim::lost_to` in `crates/torchsnap-gadget-services/src/host_api/gadget_contract.rs`.
- Tests that pin the start order: `of_two_user_gadgets_the_one_that_started_first_keeps_the_prefix` (`tests.rs`), `at_launch_the_gadget_loaded_first_owns_a_shared_prefix_whichever_start_ends_first`, `a_listed_development_gadget_keeps_its_prefix_against_a_user_gadget_that_started_first`, `an_unlisted_development_gadget_loses_a_prefix_to_the_gadget_that_started_first` (`host_services_tests/lifecycle_tests.rs`).

## Why it is worth less than it costs

The case: two gadgets that do not ship with the app, both installed and on, claiming the same prefix. ADR 0047 (take search prefixes from gadget code) already keeps user gadgets off the bundled prefixes, so this is a clash between two third-party or development gadgets. Today there is no third-party gadget at all. The only thing the start order adds over a fixed rank is that switching a gadget on does not take a prefix from a gadget that is already running. That is a nicety for a case that is very unlikely, and Settings shows who owns the prefix either way.

Cost: one global atomic, two per-slot atomics with SeqCst swaps whose interplay (`reserve_launch_rank` at launch, `note_start` taking the reserved rank or a fresh one, zeroing on stop) needs the "whichever start ends first" test to stay correct; four tests; four documents that state the rule.

## Proposal

Rank by `(!bundled, slot index)` only: the loader's order decides between equals, the same order that already decides at launch. Remove `NEXT_START`, `start_order`, `launch_rank`, `reserve_launch_rank` and the rank half of `note_start` (the `refresh.withdraw` and `status.announce` parts stay, keyed on `running`). Rewrite the four tests as one or two that pin "the gadget the loader lists first keeps the prefix", and change the rule in ADR 0044 (run a gadget's calls on a lane; new ADR that amends it), the gadget development guide, the architecture doc and the `PrefixClaim` comment.

Alternative: refuse the clash at install (the install review sees the installed gadgets' prefixes) with a clear message. That is stricter and moves the rule to a place where the author can act on it, but it needs the install review to know every installed manifest, and a development gadget would need the same check at load.

What breaks: a gadget switched on later can take a shared prefix from a running one if the loader lists it earlier. Settings already shows "<gadget> owns this prefix", so the user sees the change.

## Effort and risk

Small. Check the prefix tests in `crates/torchsnap-gadget-host`, the Settings prefix list (`PrefixClaim`), and the docs above. No WIT change.

## To assess

- Is "the one that started first" a rule Jakob wants for users, or only the way it happened to be built?
- Fixed rank by loader order, or refuse the clash at install?
- Is the loader's order stable enough to be a rule (alphabetical by id, bundled first)? Check the loader in `crates/torchsnap-gadget-host/src/gadget_loader.rs` or the app's gadget loading.

Found by Opus in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small. Rule change, but for a case with no third-party gadget yet; Settings shows the owner either way.
- Holds. More tests touch `start_order` than the four named (`tests.rs` around 591, 741, 831 and `host_services_tests/lifecycle_tests.rs`); they change too.
- The loader fix 01M8MKZHK7 that this rule's loader order rests on has no todo in the vault any more (2026-12-05). Refusing the clash at install (the alternative) needs every installed manifest in the review; not worth it now.
- Amend ADR 0044 (Prefixes), the guide, the architecture doc and `PrefixClaim::lost_to`.

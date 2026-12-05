---
title: "Path variable name list is maintained in three places"
kind: refactor
component: gadget-host
impact: low
tags: [capabilities]
---
# Path variable name list is maintained in three places

The valid `${...}` variable names are spelled out separately in three resolvers (two in `crates/torchsnap-base/src/paths.rs`, one in `gadgets/gadget-manifest/src/vars.rs`), and the tests repeat the list a fourth time. Adding or renaming a variable in one place without the others makes manifests fail with a confusing "unknown variable" error. The lists are in sync today, so this is a dual-maintenance hazard, not a live bug.

## Problem
The set of valid `${...}` variable names is spelled out
independently three times, in `crates/torchsnap-base/src/paths.rs` (the
first two) and `gadgets/gadget-manifest/src/vars.rs` (the third):

- `PlatformPaths::is_recognized`: `home | xdg-config |
  xdg-data`, plus the matching `resolve` arms;
- `GadgetPaths::is_recognized`: `gadget-data | gadget-archive`
  plus platform delegation, plus `resolve`;
- `ParseTimeResolver::is_recognized` (`gadgets/gadget-manifest/src/vars.rs`): the full five-name union
  repeated literally. The manifest crate does not depend on
  `torchsnap-base`, so a single list needs a home both can reach, or the
  subset test below across the two crates.

All three are `impl PathResolver for ...` blocks; still the same at HEAD
(2026-12-05; first checked on R3's branch `rw-r3async` on 2026-11-20).

`ParseTimeResolver` is the parse-time gate for manifests
(validators run before a `GadgetPaths` exists). Adding a new
variable to `GadgetPaths` without updating `ParseTimeResolver`
makes every manifest using it fail validation at parse time,
even though the runtime could resolve it. The reverse drift
(a name in `ParseTimeResolver` only) admits manifests that then
fail at provisioning. The unit tests hardcode the same
five-name list a fourth time (in `crates/torchsnap-base/src/paths_tests.rs`), so they
verify consistency only as long as someone also updates the
test list.

## Impact
Pure dual-maintenance hazard today, since the lists are currently in
sync. The failure mode when they drift is a confusing
"unknown variable" error pointing at a manifest that follows
the documented variable set.

## Suggested fix
Define the name list once (a `const` slice, or an enum with
`name()` and `from_name()`), derive `is_recognized` for all three
resolvers from it, and let `ParseTimeResolver` be "recognizes
everything the enum defines". A test asserting that
`GadgetPaths`-recognized names are a subset of `ParseTimeResolver`-recognized names
would lock the invariant without hardcoding names.

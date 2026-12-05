---
title: "The real-cargo gadget build test fails when DNS drops for a moment"
kind: bug
component: project
impact: low
origin: implementation
tags: [testing, tooling, gpui-rewrite]
---
# The real-cargo gadget build test fails when DNS drops for a moment

`tools/gadget-tool/tests/real_build.rs` (`a_gadget_outside_the_repository_builds_stamps_and_packs_with_the_real_cargo`) runs the real cargo on a gadget outside the repository. Its cargo resolves the SDK's dependencies from crates.io, so the test needs the network. On mother it failed three times in one evening (2026-11-30 about 18:05, about 21:30 and 2026-12-01 about 00:56), each time with `Could not resolve host: index.crates.io` after cargo's retries, and passed when run alone a minute later. Each failure turned a full gate run red for a reason the change under test did not touch.

## Problem

The test gives its demo gadget a fresh target directory but lets cargo update the registry index, so a short DNS failure fails the gate. The cause of the DNS drops on mother is not known (the USB adapter did not flap; a second IPv6 ULA prefix comes and goes on the LAN every 20 minutes or so, without a clear link to the failures).

## Suggested fix

Let the test build offline from what the workspace already fetched: run its cargo with `--offline` (or `CARGO_NET_OFFLINE=true`) and the workspace's `Cargo.lock` copied into the demo, so it resolves the same versions from the local registry cache. If a dependency is missing from the cache, the test should say "run `cargo fetch` first" instead of failing on the network. Check that `just fullcycle` and `lead-full.sh` fetch before the test runs on a fresh machine.

## Workaround until then

Run the test alone again (`cargo nextest run -p torchsnap-gadget-tool -E 'test(a_gadget_outside_the_repository_builds_stamps_and_packs_with_the_real_cargo)'`); the logbook's `tools/checks/real-build-once.sh` does that.

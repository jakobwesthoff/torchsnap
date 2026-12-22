---
title: "Check the clipboard storage tests as root on Linux"
kind: chore
component: gadgets
origin: implementation
tags: [linux, testing]
---
# Check the clipboard storage tests as root on Linux

Two clipboard storage tests in `crates/torchsnap-builtin-gadgets/src/clipboard/storage_tests.rs`, `opening_the_state_survives_a_sweep_that_fails` and `a_file_that_cannot_be_deleted_does_not_keep_its_entry`, failed in the Linux arm64 build container of the Tauri-era testbed. They make a shard directory read-only (`ReadOnlyDir` of `torchsnap_test_support`) and expect a failed delete, but the container ran as root, which can delete there. That is a hypothesis, not checked. Both tests are `cfg(unix)`, and the workspace tests pass on Linux as an unprivileged user since 2026-11-25.

## Scope

- Run the two tests as an unprivileged user and as root, for example in the build container of `packaging/linux/Containerfile` (`just linux-container`) or on the VM of `tools/linux-vm/README.md`.
- If they fail as root, make the failure independent of the user's permissions or skip them as root with a message that says why.

## Done when

Both tests pass as an unprivileged user and as root, or skip as root with a reason.

## Attached

The Tauri-era testbed (`tools/linux-testbed/` and the docs and tests that went with it, never on main) is attached as one diff of its 49 commits against main of 2026-10-24 (`linux-testbed-2026-10-24.patch`, 780 KB, apply with `git apply` on a checkout of `99edde34c`). The VM of `tools/linux-vm` replaced it as the test desktop (decided 2026-12-10, Jakob), so the patch has no use left that this todo knows of.

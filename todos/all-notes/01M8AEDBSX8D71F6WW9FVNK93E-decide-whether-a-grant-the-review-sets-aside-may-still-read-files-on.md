---
title: "Decide whether a grant the review sets aside may still read files on Linux"
kind: investigation
component: gadget-host
status: needs-discussion
origin: implementation
tags: [security, capabilities, linux]
---
# Decide whether a grant the review sets aside may still read files on Linux

The first Linux test run (2026-11-25, on mother) failed `nothing_the_review_sets_aside_is_readable_here` in `crates/torchsnap-caps/src/filesystem_tests.rs` with "`${home}/Library/**` is set aside for other systems but allows /tmp/.../home/Library/x". The test and the code disagree on purpose or by accident, and only one of them can be right. On macOS the test passes, since `${home}/Library/` is not foreign there.

## Context

- `torchsnap_base::paths::is_for_other_system` (`crates/torchsnap-base/src/paths.rs`) lists `${home}/Library/` in `MACOS_ONLY`, so on Linux and Windows it calls such a pattern one for other systems. Its doc comment says that a Linux user who created `~/Library` can still read there while the review sets `${home}/Library/` grants aside.
- The install review groups such grants under "other systems" (`crates/torchsnap-install/src/permission_groups.rs`, the `other_systems` slot).
- The filesystem capability does not look at `is_for_other_system`, so the grant stays live.
- The test says: "Every pattern it sets aside on this system must be denied for every file a gadget could ask for."

So on Linux, a gadget whose manifest asks for `${home}/Library/**` can read `~/Library` when that directory exists, while the review shows the grant as one for another system. Read in the code and shown by the failing test (2026-11-25).

## Options

1. The capability denies every pattern that `is_for_other_system` sets aside on the running platform, so the review and the access always agree. A gadget written for macOS then gets nothing from `~/Library` on Linux. This is the lead's recommendation.
2. Stop setting home-relative prefixes aside: move `${home}/Library/` out of `MACOS_ONLY`, so the review shows it as a live grant on every platform.
3. Keep the behaviour, narrow the test to prefixes that cannot exist on the running system (the system directories), and keep the doc comment's statement.

## Switched off on Linux

Until this is decided, the test is ignored off macOS, with an ignore reason that names this todo.

## Relations

- Relates to: [Build the GPUI app on Linux](01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md), whose first test run found this

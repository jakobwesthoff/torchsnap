---
title: "Load gadgets from a developer directory in release builds"
kind: feature
component: gadget-host
status: needs-discussion
origin: discussion
tags: [tooling, security]
---
# Load gadgets from a developer directory in release builds

A gadget author outside the Torchsnap repository has no fast way to run a new build of their gadget. Came up on 2026-12-08, when out-of-tree development became the documented path: the template builds in any directory with the SDK as a git dependency, but every change then means `cargo torchsnap build`, opening the archive, confirming the install review and restarting Torchsnap.

## Current state

- A debug build loads the gadgets under the `gadgets/` directory of the checkout it was built from, as development gadgets with a "Dev" badge. `enumerate_search_roots` in `crates/torchsnap-gadget-services/src/gadget_source/discovery.rs` adds that root under `#[cfg(debug_assertions)]` from `CARGO_MANIFEST_DIR`, so `TORCHSNAP_REPO_ROOT` does not move it (ADR 0018).
- A release build never reads that directory. Its roots are the bundled gadgets and the user gadgets directory `<app-data>/gadgets`.
- A `.torchsnap` install goes through the review, and an install or update applies on the next start ("Installs on restart", "Restart now").
- Whether a directory placed by hand in the user gadgets directory loads in a release build was not verified.

## Goal

An author points Torchsnap at a directory of their own, such as the parent of their gadget crates, and a release build loads the gadgets there as development gadgets: without the install review, without a copy into the user gadgets directory, ideally reloading a rebuilt gadget without a restart.

## Proposal

- A developer gadget directory in Settings → Gadgets (or a setting or environment variable without UI), added as a gadget root of the Dev kind at start.
- Reload without restart for that root, through the hot reload of the todo linked below, which covers the debug-build Dev root only.

## Open questions

- Trust: a developer directory skips the install review. Whether it needs an explicit developer mode, a one-time review of each gadget's permissions, or both.
- An ID that a developer gadget shares with an installed or bundled gadget: which one loads, and what an install of that ID does (a debug build refuses the install of a development gadget's ID today).
- Whether the user gadgets directory already serves part of this need in a release build, if a hand-placed directory loads there.

## Relations

- Relates to: [Install, uninstall and reload gadgets without an app restart](01KPDSVJ5AT6AGXST1JVA5EEVA-install-uninstall-and-reload-gadgets-without-an-app-restart.md), whose hot reload covers the debug-build Dev root only

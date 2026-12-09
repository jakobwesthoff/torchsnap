---
title: "Draw the crate overview of the reduced root workspace into the development guide"
kind: docs
component: project
horizon: next
origin: discussion
tags: [simplification]
---
# Draw the crate overview of the reduced root workspace into the development guide

Jakob found the 24 crates of the root workspace hard to keep apart. The
analysis of 2026-12-09 measured that merging does not change build time
much (the app's own build dominates); the gain is overview. Jakob decided
on 2026-12-09 (asqr session 01M9DBM6H1) to do the steps below in this
order, before the helper process work, so the helper crates land in the
new layout. The analysis with measurements and migration counts is in the
logbook `design/crates/proposal.md` of the 2026-11-25 rewrite logbook on
mother; the facts each step needs are copied here.

## Done

- Step 1, allowlists in the architecture test (fece5c024): the six leaf
  rules ban `torchsnap-*` except a `may_use` list; `CORE_FAMILY_LAYERS`
  stays a snapshot of the current edges.
- Step 2, the facade `torchsnap-core` dropped (7efd0faca..b084d15b5):
  the gadget loader and core's tests live in `torchsnap-gadget-host`, the
  mascot code in the app, and the app names every crate directly. Clippy
  ignores a `disallowed-*` path in `clippy.toml` that does not resolve,
  without a warning; each rewritten path was proven by a planted use.
- Step 3, the merges (a7a07aa7b..a68b5da2d): `torchsnap-base` holds
  `console` and `settings`; `torchsnap-gadget-services` holds `host_api`,
  `images`, `network`, `caps` and `gadget_source`. The root workspace has
  17 members. Edges that were crate borders and are now inside one crate
  are no longer checked (for example `gadget_source` reaching `storage`),
  and a few crate pairs lost a ban with them (builtin-gadgets may now use
  network and gadget-source, install may use images, storage, updates,
  control and install may use console and settings). That comes with the
  decision of no module rules inside a crate.

## What remains

Redraw the crate overview and its pictures for `docs/development.md`:
which crate holds what, how they depend on each other, and one gadget
call through them, so the picture Jakob asked for on 2026-11-27 is in
the repository. The drafts of 2026-12-09 for the old layout are in the
logbook (`design/crates/png/`, made with Graphviz).

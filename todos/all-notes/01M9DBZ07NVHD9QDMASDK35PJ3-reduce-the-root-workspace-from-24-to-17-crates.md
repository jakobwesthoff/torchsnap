---
title: "Reduce the root workspace from 24 to 17 crates"
kind: refactor
component: project
horizon: next
origin: discussion
tags: [simplification]
---
# Reduce the root workspace from 24 to 17 crates

Jakob found the 24 crates of the root workspace hard to keep apart. The
analysis of 2026-12-09 measured that merging does not change build time
much (the app's own build dominates); the gain is overview. Jakob decided
on 2026-12-09 (asqr session 01M9DBM6H1) to do the steps below in this
order, before the helper process work, so the helper crates land in the
new layout. The analysis with measurements and migration counts is in the
logbook `design/crates/proposal.md` of the 2026-11-25 rewrite logbook on
mother; the facts each step needs are copied here.

## Steps

1. **Allowlists in the architecture test.** `torchsnap-ui`,
   `-markdown`, `-gadget-ui`, `-gadget-ui-host`, `-gadget-sql` and
   `-gadget-tool` list every other `torchsnap-*` crate as banned, and
   `rule_gaps` (`crates/torchsnap-architecture/src/dependencies.rs`)
   fails when a new crate is in neither list. Rewrite each as "no
   `torchsnap-*` crate except its `*_MAY_USE` list", with a planted
   test for the new matcher. Update `docs/development.md` (the
   architecture rules) and ADR 33's paragraph on `rule_gaps`.
   `CORE_FAMILY_LAYERS` stays a snapshot of the current edges.
2. **Drop the facade `torchsnap-core`.** `gadget_loader`
   (with `register_builtin_gadgets`) moves to `torchsnap-gadget-host`
   (new edge gadget-host -> builtin-gadgets, no cycle), the mascot code to
   the app (its only user), core's integration tests and
   `examples/headless.rs` to gadget-host. The app imports each crate by
   its own name (about 660 `torchsnap_core::` paths). The app's
   `clippy.toml` names handle types through the facade; check that a
   `disallowed-types` path that no longer resolves does not pass
   silently. Update `CLAUDE.md`'s mascot paths. Check every `--exact`
   test path of self re-executing tests after the move: after the core
   split four matched nothing silently.
3. **Merge `base`, `console` and `settings` into `torchsnap-base`**
   (modules `console` and `settings`; `record!` becomes
   `torchsnap_base::record!`), and **`host-api`, `images`,
   `network`, `caps` and `gadget-source` into
   `torchsnap-gadget-services`**, in one go, as both touch the same
   manifests and rows. No module rules inside merged crates. The
   test-support features merge with them.
4. Redraw the crate overview and its pictures into `docs/development.md`.

Kept on purpose: `storage`, `gadget-runtime`, `gadget-host`,
`updates`, `control`, `install`, `markdown`, `platform`, `ui`,
`app` and the tool crates. `builtin-gadgets` stays until the native
gadgets move to WASM, then its rest folds into `gadget-host`. No
renames beyond the two new crate names: `host-api` disappears into
`gadget-services`, `gadget-ui-host` keeps its name.

## Cost

Steps 2 and 3 are about 1,800 mechanical reference changes across the
workspace and collide with any branch that touches `storage`,
`gadget-runtime` or the app's imports: do them while no other branch
is open. A test build of `-p torchsnap-gadget-services` after an edit
there takes an estimated 62 to 98 s instead of 6 to 30 s for the parts.

## Relations

- Relates to: [Run gadget compiles and other helper work in helper processes of one generic kind](01M9BVHF8M4AX95MZV53RMFETP-run-gadget-compiles-and-other-helper-work-in-helper-processes-of-one.md)

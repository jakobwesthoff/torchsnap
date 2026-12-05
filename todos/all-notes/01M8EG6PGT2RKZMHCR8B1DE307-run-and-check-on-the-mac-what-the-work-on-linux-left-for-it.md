---
title: "Run and check on the Mac what the work on Linux left for it"
kind: chore
component: project
status: blocked
origin: request
tags: [macos, testing, gpui-rewrite]
---
# Run and check on the Mac what the work on Linux left for it

Since 2026-11-25 the rewrite is built and tested on a Linux machine. Jakob
asked (2026-11-27) that everything that has to be done on the Mac later be
collected in one place, so nothing gets lost until he gives access to the
Mac again. Add to this list whenever Linux work leaves something for the
Mac; the savings in build time and disk writes to carry over have their
own list in the related todo.

## On the Mac

Done on the Mac on 2026-12-01 (asqr rounds 101 and 102): the macOS
reference pictures re-recorded and committed (`dbaffb94`); the update
rehearsal (`just rehearse-update`: offer, swap, restart into the same
profile, 9.0.1 installed, `codesign` clean); `just fullcycle` green at
`a1784a3d` (8599 tests, `bundle_tests.rs` among them, so the macOS code of
steps N8 and N1d and the update install compile and pass; `just
test-tools` 750 tests). Its first run found colour literals that the
Linux gates did not scan for (fixed `7b299ee9`). The filled-border
corners show the same fringe in the macOS reference, so the cause is
shared drawing code: own todo
[Keep the fill of a rounded div with a border inside the border at the corners](01M8RM6Y6VDWATEB92MB87QGAR-keep-the-fill-of-a-rounded-div-with-a-border-inside-the-border-at-the.md).

Jakob's hand checks on 2026-12-01 (asqr round 104):

- The "Rescan now" buttons work (he pressed them and saw results); the
  result line has no space above it, own todo
  `01M8RMK5VAHEY51WSRTTH7VANE-give-the-note-under-a-settings-row-space-above-it-instead-of-a-divider.md`.
  Counts against the real applications and the cold-cache timing were not
  checked; Jakob: enough for now.
- Cmd+, always opens Torchsnap's settings, in the launcher too. That is
  right today: no shipped gadget fills the `open_settings` slot (ZeroTier's
  settings entry uses its primary action), so the slot binding only shows
  in the tests that cover it.

What remains:

- One update from a folder the user may not write (ADR 0111), which must
  show the download offer instead of the swap. Jakob skipped it on
  2026-12-01 as too much effort for now.
- The docs site's screenshots of the developer console
  (`development/devtools.mdx`, the unreferenced `devtools-console-*.png`
  and `devtools-flat-*.png`) and of the Gadgets page
  (`settings-gadgets-pending-{dark,light}.png`, still with the removed Undo
  button) in torchsnap-docs-gpui-rewrite: Jakob allowed taking them on the
  Mac on 2026-12-01; an agent takes them with a separate test instance.

## Done when

- Every item above is done on the Mac and its result recorded here or in
  the todo it belongs to.

## Relations

- Blocked by: access to the Mac
- Relates to: [Carry the build and gate savings found on the Linux machine over to the Mac](01M8AF42Z9NQCB0A08BPD0290C-carry-the-build-and-gate-savings-found-on-the-linux-machine-over-to-the.md)

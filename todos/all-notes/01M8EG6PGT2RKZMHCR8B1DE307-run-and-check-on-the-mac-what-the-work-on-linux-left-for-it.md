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

What remains needs a person at the Mac:

- The "Rescan now" buttons of the application and the system settings
  gadgets (2026-11-29, built on Linux with fake discoveries): press both,
  compare the counts with the real applications and panes, install or
  remove an application and see it come or go in search after a rescan,
  and time an application rescan with a cold icon cache: the settings
  window gives up after 10 seconds ("The gadget did not answer in
  time"), though the rescan goes on.
- Cmd+, in the launcher (2026-11-29, step 4c): with an entry selected
  that fills its open-settings slot, Cmd+, runs the slot (a `NoAction`
  binding in the launcher's context drops the app's `OpenSettings` for
  that key); check that the menu bar's Settings item still shows Cmd+,
  and opens Torchsnap's settings outside the launcher.
- One update from a folder the user may not write (ADR 0111), which must
  show the download offer instead of the swap.
- The docs site's developer console page (`../torchsnap-docs`, branch
  `gpui-rewrite`, `development/devtools.mdx`, docs commit `3612152`) has
  no screenshots: take light and dark ones of the rewrite's console
  window and replace the unreferenced `devtools-console-*.png` and
  `devtools-flat-*.png`. Check on the way which modifier the console's
  keys use (the page writes Cmd).
- The docs site's macOS screenshots of the Gadgets page,
  `settings-gadgets-pending-{dark,light}.png` in
  torchsnap-docs-gpui-rewrite, which still show the Undo button that the
  restart step of 2026-11-30 removed.

## Done when

- Every item above is done on the Mac and its result recorded here or in
  the todo it belongs to.

## Relations

- Blocked by: access to the Mac
- Relates to: [Carry the build and gate savings found on the Linux machine over to the Mac](01M8AF42Z9NQCB0A08BPD0290C-carry-the-build-and-gate-savings-found-on-the-linux-machine-over-to-the.md)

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

The macOS reference pictures of every story and window scene were
re-recorded on the Mac at `18f8930f` (2026-12-01, asqr round 101) and
committed; the items below are what remains.

- The macOS gates (`just fullcycle`) over every commit made on Linux. The
  Linux gates ran on them; the macOS ones have not since the move.
- `just test-tools`: the tool tests that need macOS are skipped on Linux,
  among them the release recipe tests that phase 0 of the gadget UI plan
  changed (`92ae5ae3`); they ran only on Linux, where they skip.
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
- The identifier step N8 (gadget ids and item ids as types, 2026-11-30)
  changed signatures across the host crates; code under
  `cfg(target_os = "macos")` was edited by hand and never compiled on
  Linux. The macOS gates (first item) find what it missed.
- The docs site's developer console page (`../torchsnap-docs`, branch
  `gpui-rewrite`, `development/devtools.mdx`, docs commit `3612152`) has
  no screenshots: take light and dark ones of the rewrite's console
  window and replace the unreferenced `devtools-console-*.png` and
  `devtools-flat-*.png`. Check on the way which modifier the console's
  keys use (the page writes Cmd).
- The corners of a filled `div` with a light border and a radius: on
  Linux the fill shows past the border at the rounded corners, clearest
  in `primitives-tones-and-fills-light` (the accent box). Check whether
  the macOS rendering does the same, which says whether the cause is
  GPUI's quad drawing or the Linux renderer.

- The docs site's macOS screenshots of the Gadgets page, `settings-gadgets-pending-{dark,light}.png` in
  torchsnap-docs-gpui-rewrite, which still show the Undo button that the
  restart step of 2026-11-30 removed.

- Compile and test the update install that the step of 2026-11-30
  (asqr round 95, ADR 0111) rewrote on Linux by reading only: no
  compiler for the Apple target works here (`cargo check --target
  aarch64-apple-darwin` stops in the C build scripts of `blake3` and
  `aws-lc-sys`). Files: `crates/torchsnap-platform/src/macos/bundle.rs`,
  `macos/bundle_tests.rs` and the macOS-gated items of
  `error_summary.rs` (the kinds `NotWritable` and `CannotSwap`). Check
  `volume_of` reading `f_fstypename` through `c_chars_to_string`,
  `volume_can_swap` (`fs_type == "apfs"`), `bundle_is_writable`, and
  `install` with `swap_failure` and `touch`; the install tests that swap
  return early off APFS. The update in place passed on the Mac on
  2026-12-01 (`just rehearse-update` at `18f8930f`: offer, swap,
  restart into the same profile, 9.0.1 installed, `codesign` clean,
  nothing left behind), so the library code compiles and the swap works;
  left: `bundle_tests.rs` under the macOS gates (first item), and one
  update from a folder the user may not write, which must show the
  download offer (by hand, with Jakob).

- Compile the macOS code that naming step N1d (2026-12-01) changed by
  reading only, `EntryIcon` to the kit's `Icon` and its imports:
  `crates/torchsnap-builtin-gadgets/src/system_commands/macos_commands/`
  `appearance.rs`, `power.rs`, `utilities.rs`, and the macOS-only test
  `app_icons_come_from_the_workspace` in
  `crates/torchsnap-app/src/test_support/mock_launcher_tests.rs`.

## Done when

- Every item above is done on the Mac and its result recorded here or in
  the todo it belongs to.

## Relations

- Blocked by: access to the Mac
- Relates to: [Carry the build and gate savings found on the Linux machine over to the Mac](01M8AF42Z9NQCB0A08BPD0290C-carry-the-build-and-gate-savings-found-on-the-linux-machine-over-to-the.md)

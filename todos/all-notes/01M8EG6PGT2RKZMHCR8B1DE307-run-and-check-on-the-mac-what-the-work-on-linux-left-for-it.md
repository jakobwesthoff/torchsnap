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

- The macOS gates (`just fullcycle`) over every commit made on Linux. The
  Linux gates ran on them; the macOS ones have not since the move.
- `just test-tools`: the tool tests that need macOS are skipped on Linux,
  among them the release recipe tests that phase 0 of the gadget UI plan
  changed (`92ae5ae3`); they ran only on Linux, where they skip.
- The macOS references of the `Primitives` screenshot stories
  (`crates/torchsnap-ui/tests/visual/stories/primitives.rs`), which only
  have Linux references: `just test-visual-update`, look at the twelve
  new PNGs, commit them. Until then `just test-visual` fails on the Mac.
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
- The round 45b contrast steps (`fb66452e`: muted text gray 11,
  placeholder gray 10, error text red 11, focus ring accent 10, the light
  sidebar's selection and hover) changed 184 macOS references: badges,
  banners, buttons and key caps with focus, column headers, the console,
  disclosures, the hint bar, every `launcher-*`, rows, selects, every
  `settings-*`, the shortcut recorder, the sidebar, switches, text
  fields, theme text and every `welcome-*`. Re-record them all on the Mac
  and look at a sample; seven changed Linux references have no macOS
  copy yet (`components-badges`, `launcher-icon-kinds`,
  `launcher-view-list-end`, `launcher-view-list-with-detail-image-failed`,
  `launcher-view-placeholder-selected`,
  `primitives-pictures-that-do-not-come`, `primitives-text-in-a-row`).
- Later colour and component changes made on Linux changed more macOS
  references, each listed in its commit's report in the logbook: round 86
  (`524fbdd6`: badge fill step 4 in a selected row; launcher-view-sections,
  launcher-view-confirm, components-group, -list-entries,
  -list-with-detail), the long text story (`2fa45ff5`: components-long-text,
  new) and accent text orange 11 (`39d840c5`: 82 references, among them
  every launcher scene with a search highlight, badges, banners, markdown
  views and the welcome page). Re-record every reference whose Linux copy
  changed since the move, as the item above says, and look at them.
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
- The macOS references of the launcher scenes that changed on Linux:
  `launcher-view-grid-{light,dark}` (the emoji caption in `base` on a
  28 pt row, `e413b4c2`) and `launcher-view-placeholders-{light,dark}`
  (a list scrolled down rests with its bottom row whole, `f72b47d4`)
  still show the old look. Re-record them and every other scene whose
  Linux reference changed since the move, and look at each.
- The corners of a filled `div` with a light border and a radius: on
  Linux the fill shows past the border at the rounded corners, clearest
  in `primitives-tones-and-fills-light` (the accent box). Check whether
  the macOS rendering does the same, which says whether the cause is
  GPUI's quad drawing or the Linux renderer.

- The emoji grid at 36 pt (`IconSize::Xl` in 64 pt cells, set in the
  emoji picker on 2026-11-28 after asqr rounds 73 and 75): Jakob judged
  it on Linux pictures with Noto Color Emoji and wants to see it on the
  Mac, where Apple Color Emoji look smaller. 44 and 48 pt were shown as
  alternatives (they need a new kit icon size on the wire). Jakob,
  2026-11-28 23:55: if they do look smaller on the Mac, go one size
  larger (44 pt, a new kit icon size), or they are too small again.

- Re-render the whole macOS reference sets, once, when the rewrite is at
  a sensible point and there is Mac time (Jakob, asqr round 96,
  2026-11-30): `crates/torchsnap-ui/tests/references/` and
  `crates/torchsnap-app/tests/references/` for macOS, stories and window
  scenes. Until then the macOS files stay as they are and lag the Linux
  ones; the 20 stories with a Linux reference and no macOS one are
  recorded in the same run. Every scene keeps both appearances, light and
  dark, so each is recorded and looked through in both.
  The same run covers the docs site's macOS screenshots of the Gadgets
  page, `settings-gadgets-pending-{dark,light}.png` in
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
  return early off APFS. Then an update in place on the Mac (`just
  rehearse-update`), and once from a folder the user may not write, which
  must show the download offer.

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

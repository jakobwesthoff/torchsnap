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
reference pictures re-recorded and committed (`4ed0a8e5`); the update
rehearsal (`just rehearse-update`: offer, swap, restart into the same
profile, 9.0.1 installed, `codesign` clean); `just fullcycle` green at
`15c6a996` (8599 tests, `bundle_tests.rs` among them, so the macOS code of
steps N8 and N1d and the update install compile and pass; `just
test-tools` 750 tests). Its first run found colour literals that the
Linux gates did not scan for (fixed `d6aa9b49`). The filled-border
corners show the same fringe in the macOS reference, so the cause is
shared drawing code: own todo
[Keep the fill of a rounded div with a border inside the border at the corners](01M8RM6Y6VDWATEB92MB87QGAR-keep-the-fill-of-a-rounded-div-with-a-border-inside-the-border-at-the.md).

Jakob's hand checks on 2026-12-01 (asqr round 104):

- The "Rescan now" buttons work (he pressed them and saw results); the
  result line had no space above it, fixed the same day (the note under a
  settings row takes a row's vertical padding).
  Counts against the real applications and the cold-cache timing were not
  checked; Jakob: enough for now.
- Cmd+, always opens Torchsnap's settings, in the launcher too. That is
  right today: no shipped gadget fills the `open_settings` slot (ZeroTier's
  settings entry uses its primary action), so the slot binding only shows
  in the tests that cover it.

The docs site's pictures of the developer console and the Gadgets page are
rendered by the docs gallery (`d3beac649`, `4d14235b2`, torchsnap-docs
`042a7ef`), no longer taken on the Mac; the old `devtools-flat-*` pictures
went, as the rewrite's console has no flat view.

What remains:

- Look at the macOS references. They were recorded again on the Mac for
  every story and window scene (`5bcb1332e` on 2026-12-03, and `4cc445f10`
  on 2026-12-04 after the GPUI update to Zed `2ef6b6b4`), so the Linux
  and macOS sets have the same files, including the console thread scenes
  (`console-threads-*`), the full grids (`launcher-view-grid-full-*`) and
  `launcher-last-row-without-footer-*`, and the `drop-zone-disabled-*`
  pair is gone. What is left is the human look at them: that the key caps'
  symbols come from Inter, as on Linux, and, for the horizontal scrollbar
  strip, a run with System Settings set to always show scrollbars or with
  a mouse attached (outside the launcher the bar stands in its strip, in
  the launcher it shows on hover only, ADR 64). The update to Zed
  `2ef6b6b4` shifts glyph edges by sub-pixel amounts and shadows by a few
  brightness levels, so 247 pictures of the two sets changed (the CHANGELOG
  says why).
- One update from a folder the user may not write (ADR 0025), which must
  show the download offer instead of the swap. Jakob skipped it on
  2026-12-01 as too much effort for now.
- Updates in threads (2026-12-02, thread step 5): `macos/bundle_tests.rs`
  in `torchsnap-platform` does not compile on Linux (blake3 needs the Apple
  C compiler), so its changes are unbuilt: the `THREAD` const, the
  `.install(..., THREAD)` calls and the new test
  `a_refused_swap_is_logged_in_the_thread_of_its_update`. That test relies
  on `ReadOnly::new(&paths.apps)` making `renamex_np` fail with EACCES, like
  `install_into_a_folder_the_user_may_not_change_is_a_not_writable_error`,
  and returns early unless `swaps_in_the_temp_folder()` holds. Run the
  platform `macos::bundle` tests. In a real update run, check that the
  console shows `update:<version>` on the check, download, swap, restart
  and swap-error records. The thread of the `could not touch` warning is
  tested nowhere.
- Control socket bound directly at its path (ADR 0057, 2026-12-03, built and tested on
  Linux only): run `just test-control` and the takeover tests on the Mac. The
  private-directory reserve `CONTROL_PRIVATE_DIR_RESERVE` is still in
  `macos/single_instance.rs` (`SHORT_DIR_ROOM`, length checks), its tests,
  and `crates/torchsnap-app/tests/control.rs`; ADR 32
  states the 103-byte rule with it. Removing it moves the point where the
  sockets go to the short directory; do it with the Mac tests (todo
  01M8MKBRXJ touches the same helper).
- Tray after muda 0.22 and tray-icon 0.28 (2026-12-04, commit `5ac8fab3`;
  compiled and linted on the Mac, never run): `macos/tray.rs` wraps the menu
  event handler in an `Arc` and builds the icon with `with_icon_templated`.
  In a bundle, check that a left click on the menu bar icon toggles the
  launcher, a right click opens the menu, a menu item reaches the app, and
  the icon is tinted in a light and a dark menu bar.
- `filesystem::pick_file` (ADR 0066, 2026-12-07, built and tested on Linux
  only): in a bundle, press Import… on the dictionary's settings page and
  check the system file panel: it shows all files and the host checks the
  extension after the pick (a `.pdf` shows "<name> is not a .txt or .gz
  file" in the status), Cancel changes nothing, and the launcher still
  answers while the panel is open. A second press of Import… while the panel
  is open does not open another.
- The dictionary gadget (2026-12-07, built and tested on Linux only):
  record the macOS references of its 28 scenes,
  `launcher-view-dictionary-*` and `settings-dictionary-*` in light and
  dark, and look at them (the settings scenes show the Download and Import…
  actions). In a bundle, download the word list from its settings page,
  import a picked `.gz` with Import…, and type `dict laufen` while an import
  runs.

## Done when

- Every item above is done on the Mac and its result recorded here or in
  the todo it belongs to.

## Relations

- Blocked by: access to the Mac
- Relates to: [Carry the build and gate savings found on the Linux machine over to the Mac](01M8AF42Z9NQCB0A08BPD0290C-carry-the-build-and-gate-savings-found-on-the-linux-machine-over-to-the.md)

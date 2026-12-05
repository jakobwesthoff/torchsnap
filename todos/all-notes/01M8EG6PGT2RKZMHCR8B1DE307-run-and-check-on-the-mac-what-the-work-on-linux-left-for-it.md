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
  result line had no space above it, fixed the same day (the note under a
  settings row takes a row's vertical padding).
  Counts against the real applications and the cold-cache timing were not
  checked; Jakob: enough for now.
- Cmd+, always opens Torchsnap's settings, in the launcher too. That is
  right today: no shipped gadget fills the `open_settings` slot (ZeroTier's
  settings entry uses its primary action), so the slot binding only shows
  in the tests that cover it.

The docs site's pictures of the developer console and the Gadgets page are
rendered by the docs gallery (`9801808f1`, `0770e9ed5`, torchsnap-docs
`52240cd`), no longer taken on the Mac; the old `devtools-flat-*` pictures
went, as the rewrite's console has no flat view.

What remains:

- Record the macOS references again (`just test-visual-update` on the
  Mac) and look at every changed picture. Since `dbaffb94` these commits
  changed Linux references: `5ac85c39` (hint bar grows), `bb86ad6b` (row
  note padding), `77bc7466` (dark selection warm grey), `e2a4ff53`
  (outlined dialog cancel), `6562c2c2` (query preview, new scene
  `launcher-view-calc-preview`), `dcf2c358` (section inset, new scene
  `settings-stats`), `03fd2690` (statistics in `Sm`), `cf6153ba` (key
  caps in Inter) and the light warning badge (2026-12-01, the badges and
  the install review dialog) and the update window's release notes in
  every state (2026-12-01, `update-downloading`, `-ready`, `-failed`), `414fd60a`
  (one-line footer: every `launcher-*` scene 24 pt shorter, new
  `launcher-hints-open`, story `hint-bar-more` replaces `hint-bar-wrapped`,
  whose macOS pair is already deleted) and `0fce5c21` (rounded corners:
  `components-group-*`, new `components-group-selected-at-its-ends` and
  `primitives-picture-in-a-rounded-box`) and the horizontal scrollbar strip
  (2026-12-01, `components-code-*`, `components-long-text-*`; on the Mac
  also check with System Settings set to always show scrollbars, or with a
  mouse attached: outside the launcher the bar stands in its strip, in the
  launcher it shows on hover only, ADR 64), and the vertical strip
  (2026-12-01: settings pages, lists with a vertical bar,
  `select-long-list-open`, `sidebar-short-window`; since 2026-12-03 the
  launcher view lists take no strip), and the 2 pt inset at both ends of
  every track (2026-12-03: every picture that shows a bar),
  and the framed fields (2026-12-01: `console-*`, `settings-weather-*`,
  `settings-developer-*`, every `text-field-*` plus the new `text-field-invalid`,
  every `select-*`, `shared-states-*`, `column-header-*`).
  Also `settings-developer-*` again for the log level's Off choice
  (2026-12-02), and from the night of 2026-12-02: the story pictures
  `primitives-rows-in-their-states-*`, `primitives-virtual-list-with-sections-*`,
  the new `components-list-with-detail-wide-*`, `components-card-*`, every
  `badge-*`, `button-*`, `filter-pill-*`, `key-cap-default-*`, `tooltip-short-*`,
  `settings-general-footer-*`, `launcher-mascot-info-*` and the new
  `launcher-last-row-without-footer-*`; from 2026-12-02 every `slider-*` and
  `shared-states-disabled-*` (slider track step 8), and every picture with an
  off switch or a progress bar (track colour: `switch-*`, `progress-bar-*`,
  `section-rows-*`, the settings and welcome scenes with switches,
  `update-downloading-*`, `update-ready-*`, `launcher-view-busy-*`); the
  mascot overlay pair `launcher-mascot-info-*` again (full text colour, one
  scene); `shared-states-disabled-*` again (drop zone pair gone, story
  shorter), and delete the macOS pair of `drop-zone-disabled-*`. Check on the Mac that the key caps' symbols now come
  from Inter, as on Linux.
- One update from a folder the user may not write (ADR 0025), which must
  show the download offer instead of the swap. Jakob skipped it on
  2026-12-01 as too much effort for now.
- The console's thread scene (2026-12-02, `da6ff4be`): create the macOS
  references `console-threads-{light,dark}` and
  `console-threads-filtered-{light,dark}` (Linux has them).
- Grids fill their height with whole rows (2026-12-02): update the macOS references
  `launcher-view-grid-*` and `primitives-virtual-grid-*`, and create
  `launcher-view-grid-full-*` and `launcher-view-grid-full-end-*` (Linux has them).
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
  `crates/torchsnap-app/tests/control.rs` and `tools/update-rehearsal`; ADR 32
  states the 103-byte rule with it. Removing it moves the point where the
  sockets go to the short directory; do it with the Mac tests (todo
  01M8MKBRXJ touches the same helper).
- Tray after muda 0.22 and tray-icon 0.28 (2026-12-04, commit `9d716132`;
  compiled and linted on the Mac, never run): `macos/tray.rs` wraps the menu
  event handler in an `Arc` and builds the icon with `with_icon_templated`.
  In a bundle, check that a left click on the menu bar icon toggles the
  launcher, a right click opens the menu, a menu item reaches the app, and
  the icon is tinted in a light and a dark menu bar.

## Done when

- Every item above is done on the Mac and its result recorded here or in
  the todo it belongs to.

## Relations

- Blocked by: access to the Mac
- Relates to: [Carry the build and gate savings found on the Linux machine over to the Mac](01M8AF42Z9NQCB0A08BPD0290C-carry-the-build-and-gate-savings-found-on-the-linux-machine-over-to-the.md)

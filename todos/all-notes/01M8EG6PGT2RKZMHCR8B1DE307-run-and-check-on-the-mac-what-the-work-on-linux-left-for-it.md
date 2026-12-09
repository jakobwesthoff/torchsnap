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
- The tray after muda 0.22 and tray-icon 0.28 (`5ac8fab3`) works in the
  installed 0.17.0-beta.4 (2026-12-08, asqr round 232).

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
  Linux only): run `just test-control` and the takeover tests on the Mac.
  Run on 2026-12-08: the reserve `CONTROL_PRIVATE_DIR_RESERVE` is
  removed with its tests and the length in `tools/update-rehearsal`;
  `cargo test -p torchsnap-platform` passes (334 tests), and `just
  test-control` passes except the screenshot test over ssh, which needs
  the GUI session (passes there, `docs/development.md`, "Control channel
  tests"). The rebind test is deleted. Left: the one run of
  `a_settings_pane_is_found_and_ready_to_open` that timed out in a full
  run, which 25 later runs did not repeat.
- The compile helper in the signed bundle (ADR 73, built and measured
  unsigned only): `tools/verify-bundle --signed --check-helpers` on a
  signed bundle, and one cold start of the signed bundle on an empty
  profile with `footprint` of the app 60 s after it. The unsigned headless
  example measured 24.5 MB cold idle (ADR 74).
- GPUI 0.3.0 from crates.io (ADR 75, built and tested on Linux only).
  Nothing of its Apple code could be built on Linux.
  - `cargo build` of `gpui_platform_apple` and `gpui_platform_macos`,
    also offline with a warm cache and in CI. In the registry there is no
    sibling `../gpui`, so the build script of `gpui_platform_apple` finds
    the shader sources through `cargo metadata`.
  - `just fullcycle` (with `bundle-smoke`, which Linux has no recipe for)
    and `just test-visual` with the macOS references. The Linux
    references did not move, but the per-window glyph cache (#67917),
    `zed-font-kit` from crates.io and the Metal changes can shift pixels.
    Review a moved reference as PNG before `just test-visual-update`.
  - `just test-control` (feature `window-screenshot`); its
    `the_settings_window_opens_on_the_requested_section` asserts the
    section right after `window.open`, which now answers once the window
    is shown.
  - `just bundle`, `just sign-bundle`, `just notarize-app` (needs the
    notarization credentials), `just docs-gallery`.
  - By hand: launcher hotkey show and dismiss with no title bar flash
    (the panel is prepared in the build closure), the launcher on a second
    display, the settings, welcome, update and console windows, the tray
    items, text field IME composition and a click during it (#67975),
    VoiceOver on the text field.
  - By hand: a gadget shortcut that opens a view in the hidden launcher,
    also with Reduce motion on: no frame of the result list shows before
    the view. A flash becomes a todo of its own.
  - The CHANGELOG entry of the move names no user-visible GPUI change
    yet; add those the session confirms, such as the IME fix (#67975).
  - The minimum macOS stays 12.0: the build script of
    `gpui_platform_apple` passes `-mmacosx-version-min=12.0`. Check the
    bundle binary's `LC_BUILD_VERSION`.

## Done when

- Every item above is done on the Mac and its result recorded here or in
  the todo it belongs to.

## Relations

- Blocked by: access to the Mac
- Relates to: [Carry the build and gate savings found on the Linux machine over to the Mac](01M8AF42Z9NQCB0A08BPD0290C-carry-the-build-and-gate-savings-found-on-the-linux-machine-over-to-the.md)

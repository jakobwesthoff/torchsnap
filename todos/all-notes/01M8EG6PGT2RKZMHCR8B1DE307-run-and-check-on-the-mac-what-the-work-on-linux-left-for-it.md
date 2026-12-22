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
  the launcher it shows on hover only, ADR 57). The update to Zed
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
- Control socket bound directly at its path (ADR 0032, 2026-12-03, built and tested on
  Linux only): run `just test-control` and the takeover tests on the Mac.
  Run on 2026-12-08: the reserve `CONTROL_PRIVATE_DIR_RESERVE` is
  removed with its tests and the length in `tools/update-rehearsal`;
  `cargo test -p torchsnap-platform` passes (334 tests), and `just
  test-control` passes except the screenshot test over ssh, which needs
  the GUI session (passes there, `docs/development.md`, "Control channel
  tests"). The rebind test is deleted. Left: two full runs had one
  search test time out (`a_settings_pane_is_found_and_ready_to_open`
  before 2026-12-08, `an_application_is_found_with_its_icon` on
  2026-12-10), each passing alone and in the full runs after it. Since
  `f4af39e08` a search that gives up prints its last snapshot, so the
  next timeout shows what the launcher held.
- GPUI 0.3.0 from crates.io (ADR 33): done on the Mac on 2026-12-09 and
  2026-12-10 except one build check. `just fullcycle` with `bundle-smoke`
  (9715 tests), `just test-visual`, `just docs-gallery`, `just bundle`
  with the minimum macOS 12.0 in `LC_BUILD_VERSION`, signed with the
  Developer ID and notarized (accepted, stapled), and
  `tools/verify-bundle --signed --stapled --check-helpers` on it, so the
  compile helper works in the signed bundle (ADR 63). `just test-control`
  passes in Jakob's session (15 tests) after three fixes: the recipe
  builds the compile helper in the same cargo call (`4278d0774`; without
  it every WASM gadget of a test instance failed to start),
  `window.screenshot` waits for a running fade-in (`1f2659709`; the
  launcher came out fully transparent), and the launcher notice lost its
  own bottom border, which stuck out under the card's rounded corners
  when no results followed (`210e760b0`, macOS references `892f4e087`).
  Jakob's hand checks on a signed bundle passed: launcher hotkey with no
  title bar flash, the windows, the tray, IME composition with a click
  during it, VoiceOver on the text field, and a gadget shortcut into the
  hidden launcher, also with Reduce motion. Whether 0.17.0 had the IME
  bug (#67975) was not checked, so the CHANGELOG names no IME fix.
  Memory of the signed bundle with `tools/bench-memory`: cold idle 68.8
  MB at 10 s and 36.6 MB at 60 s, warm idle 30.3 MB, launcher open 192
  MB (2026-12-05: 113, 56, 37-39, 194-198). 150 rounds of the warm
  scenario in one process grew the idle footprint from 74 to 78 MB,
  flattening, so no leak per query.
  Left: `cargo build` of `gpui_platform_apple` offline with a warm cache
  and in CI. In the registry there is no sibling `../gpui`, so its build
  script finds the shader sources through `cargo metadata`.

- The drawn title bar of the auxiliary windows (ADR 67, 2026-12-10,
  built and tested on Linux only). Record the macOS references of
  `torchsnap-ui` (`window-chrome-titled-*` with the 32 point strip, and
  the new `window-chrome-client-titled-*`, `-buttons-left-*`,
  `-untitled-*` and `-maximized-*`) and of `torchsnap-app` (`welcome-*`,
  six scenes; `console*`, seven scenes; `update-*`, four scenes); the
  Settings references must come out unchanged. Then check by hand: the
  Developer Tools and Software Update windows with the transparent bar,
  their traffic lights at AppKit's place and their content at the size
  `WINDOW_SIZE` now leaves (Jakob decides whether the sizes stay); a
  drag and a double click on each bar; that the red button and Cmd+W
  close Settings, Console and Update with their fade, and that the
  Welcome refuses both until it has finished (the system's close now
  goes through `registry::close`); and that a scrolled Settings page
  stays below the 32 point strip under the traffic lights.

- The View trace switch on the Developer page of Settings (2026-12-17,
  built and tested on Linux only). Record the macOS references
  `crates/torchsnap-app/tests/references/settings-developer-{light,dark}.png`
  with `just test-visual-update`; they gain the Control API section with
  the View trace switch, greyed while the Control API is off. Run
  `just test-control`: its `the_console_refuses_to_open_while_it_is_disabled`
  now expects the error code `-1`.

## Done when

- Every item above is done on the Mac and its result recorded here or in
  the todo it belongs to.

## Relations

- Blocked by: access to the Mac
- Relates to: [Carry the build and gate savings found on the Linux machine over to the Mac](01M8AF42Z9NQCB0A08BPD0290C-carry-the-build-and-gate-savings-found-on-the-linux-machine-over-to-the.md)

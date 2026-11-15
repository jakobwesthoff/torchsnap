---
title: "Verify parity, accessibility and memory before the GPUI release"
kind: chore
component: project
status: blocked
impact: high
origin: discussion
tags: [gpui-rewrite, accessibility, memory, testing]
---
# Verify parity, accessibility and memory before the GPUI release

The checks that gate the cutover and the first GPUI release, once every window exists. Several need Jakob at the machine, a second monitor, VoiceOver or a throwaway macOS user account, so they are scheduled by the lead because only one Torchsnap instance may run at a time (shared profile, `control.sock`, global hotkey). LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; PKG (waves 7), ARCH, REL (section 12 and 14), DOCS are the plan files named in the plan todo.

## Scope

- QA1 accessibility pass: walk every window by keyboard and with VoiceOver, check roles, labels, values and stable ids, fix what is cheap, and list every gap with its window and control. Jakob's rule: accessibility is best effort and every gap becomes a todo tagged `accessibility`. Expected gaps (inferred from the GPUI gap research): custom components need role, label, value and ids by hand, the shortcut recorder and the text field need `on_a11y_action`, drawn controls such as the slider and the virtual list may have no VoiceOver semantics. File an accessibility umbrella plan todo (replacing `01KMH2C7PEM81PX3TWGQHSZ4TJ`) and one todo per gap (6 to 15 expected). Doc note: what each window offers by keyboard, and the list of gaps.
- QA2 parity run with Jakob: one walk through every flow against the React app (main checkout built from 0.16.0) for design sign-off, light and dark, plus a second monitor with another scale factor (frame, icons, mascot size, level over fullscreen apps). Findings become fixes in the owning step or todos. Person-only checks collected in `LOG/for-jakob.md`: tray left click with the launcher open closes it and it stays closed, Cmd+W on the only window returns typing to the previous app, shortcut recorder on two keyboard layouts, a real tray right click.
- QA3 memory phases per window: `bench-memory` scenarios idle, open, closed and idle after close for each window (ARCH 9.1 item 9) and the launcher show and hide cycles of todo `01M5NN8CDSGFF7YZX7YHM7371V`; scenario additions in `tools/bench-memory` (the cutover edits its paths later). Baseline numbers of the experiment: launcher visible 165 MB GPUI against 279 MB Tauri, idle after dismiss 35 MB against 164 MB.
- R11 update rehearsals: two hops with the real app. First hop: an installed Tauri build (v0.15.0 and v0.16.0 test builds; the 0.12 to 0.15 clients use updater 2.12.0 with direct spawn and no chmod) updates into a GPUI candidate; the hop cannot be isolated from the real profile, so it runs in a throwaway macOS user account (Jakob, release day). Check: GPUI app starts, the show-launcher marker consumed, settings, gadgets and databases carried over, the LaunchAgent plist path still points at an existing executable, no Gatekeeper prompt, the old process gone and the new instance not refused by the predecessor, `control info` on the real directory. Second hop: that candidate updates into the next candidate with the GPUI updater, through a staging feed. The first GPUI release is published only after this passes (REL section 14, risk 1).
- A candidate release run end to end with a signed, notarized DMG: the Homebrew cask bump of README step 9 plus the cask's `depends_on macos` and `zap` paths for the GPUI app (Jakob).

## Done when

QA2 signed off by Jakob; QA1's gaps filed as todos; memory phases recorded and compared against the experiment numbers; both hops passed and written into the release notes or REL's results; the gadget UI design todo is decided so the release does not ship without it.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
- Depends on: [Build the update engine, installer and state machine without Tauri](01M7G99SJ5PC77D8CFCXVFYCGC-build-the-update-engine-installer-and-state-machine-without-tauri.md)
- Depends on: [Redesign logging and move the dev console to GPUI](01M7G9ASWVSNN839BM9JTFA0Z6-redesign-logging-and-move-the-dev-console-to-gpui.md)
- Depends on: [Assemble, sign and package the GPUI app without the Tauri bundler](01M7G9ASYWV29T76KVP91C2NP3-assemble-sign-and-package-the-gpui-app-without-the-tauri-bundler.md)
- Depends on: [Keep the launcher at parity with seasonal mascots and the overlay](01M7G9BFG1JPGRDBHEB95JA1MK-keep-the-launcher-at-parity-with-seasonal-mascots-and-the-overlay.md)
- Depends on: [Declare gadget settings in the manifest and migrate the bundled gadgets](01M7G9CFN7HTFQZZ704X77XEWG-declare-gadget-settings-in-the-manifest-and-migrate-the-bundled-gadgets.md)
- Depends on: [Rebuild the gadget install flow in GPUI](01M7G9CFQR07PXQS8YRW2BX33R-rebuild-the-gadget-install-flow-in-gpui.md)
- Depends on: [Build the welcome window in GPUI](01M7G9CFSS2JCG5E8H6TVBWCVZ-build-the-welcome-window-in-gpui.md)
- Depends on: [Decide how gadgets provide UI without a WebView](01M7G96Y9FAEZ0CXSZ261GQ37P-decide-how-gadgets-provide-ui-without-a-webview.md)
- Relates to: [Make the launcher accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-the-launcher-accessible.md), replaced by the umbrella filed here
- Relates to: [Measure the launcher's memory over show-hide cycles on macOS](01M5NN8CDSGFF7YZX7YHM7371V-measure-the-launchers-memory-over-show-hide-cycles-on-macos.md), becomes the GPUI measurement

---
title: "Verify parity, accessibility and memory before the GPUI release"
kind: chore
component: project
impact: high
origin: discussion
tags: [gpui-rewrite, accessibility, memory, testing]
---
# Verify parity, accessibility and memory before the GPUI release

The checks that gate the cutover and the first GPUI release, once every window exists. Several need Jakob at the machine, a second monitor, VoiceOver or a throwaway macOS user account, so they are scheduled by the lead because only one Torchsnap instance may run at a time (shared profile, `control.sock`, global hotkey). LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; PKG (waves 7), ARCH, REL (section 12 and 14), DOCS are the plan files named in the plan todo.

## Scope

What the code and the tests of the packages already cover is merged. These checks need Jakob at the machine, a second monitor, VoiceOver or a throwaway macOS user account, and they are scheduled one at a time because only one Torchsnap instance may run (shared profile, `control.sock`, global hotkey):

- **QA2 parity run with Jakob:** one walk through every flow against the React app (main checkout built from 0.16.0) for design sign-off, light and dark, including the launcher mascot against the old one, plus a second monitor with another scale factor (frame, icons, mascot size, level over fullscreen apps). Findings become fixes in the owning step or todos. Try the build with `cargo run -p torchsnap-app` or `just bundle` against a profile directory (`TORCHSNAP_PROFILE_DIR=<absolute temp dir>`) or after quitting the installed Torchsnap.
- **Person checks left by the packages:**
  - Tray: a real right click shows the menu, "Open Settings" opens the window, "Quit" exits, the icon tints in the light and the dark menu bar; with the launcher open a left click on the icon closes it and it stays closed.
  - After Cmd+W on the only open window, typing goes to the previously frontmost app.
  - A titled window from the Accessory app: typing into a text field, Cmd+W, Cmd+C/V/X/A.
  - Shortcut recorder on two keyboard layouts, and Cmd+Shift+Space once to see whether the commit comes from the key up or from the modifiers' release.
  - Reduce Motion: switch it on in System Settings and see that the build reads it.
  - Launch at login: switch it on, log out and in; the plist is the same `Torchsnap.plist` the Tauri build wrote.
  - Console: with `devConsole.enabled` on, open Developer Tools from the tray and check the list, filters, the "N new" pill while scrolled up, copy per row and copy all, Cmd+K, Cmd+F, and the one-time crash note; with it off the tray item is hidden.
  - Launcher: with an isolated profile, `TORCHSNAP_GPUI_SHOW=1 TORCHSNAP_GPUI_QUERY=safari` shows an app row with icon and a query for a settings pane shows its row; double click on the mascot and its fade.
  - Welcome: first run on a temporary profile, the launcher shortcut finishes it.
  - Install: a real Finder drop, "Open With" of a `.torchsnap` file, a second launch with an archive argument, "Restart now".
  - The first dmgbuild DMG next to a 0.16.x DMG in Finder: icon and label size.
- **VoiceOver walk:** see the accessibility todo "Walk Torchsnap with VoiceOver and fix what it reads wrong" under the accessibility umbrella; its answers are filed as gap todos.
- **Memory:** QA3 measured every window and the launcher cycles (about 23 MB idle, 47 to 58 MB open, launcher flat after 10 cycles; the experiment's launcher numbers were 165 MB visible against 279 MB for Tauri and 35 MB against 164 MB idle after a dismiss). What is left is the painted-mascot check of the todo "Check that each launcher memory cycle paints a different mascot".
- **R11 update rehearsals:** two hops with the real app. First hop: an installed Tauri build (v0.15.0 and v0.16.0 test builds; the 0.12 to 0.15 clients use updater 2.12.0 with direct spawn and no chmod) updates into a GPUI candidate. The hop cannot be isolated from the real profile, so it runs in a throwaway macOS user account (Jakob, release day). Check: GPUI app starts, the show-launcher marker consumed, settings, gadgets and databases carried over, the LaunchAgent plist path still points at an existing executable, no Gatekeeper prompt, the old process gone and the new instance not refused by the predecessor, `control info` on the real directory. Second hop: that candidate updates into the next candidate with the GPUI updater, through a staging feed (`tools/update-rehearsal`). The first GPUI release is published only after this passes.
- **A candidate release run end to end** with a signed, notarized DMG, and the Homebrew cask bump (todo "Update the Homebrew cask for the GPUI app").

## Done when

QA2 signed off by Jakob; the person checks and the VoiceOver walk done with their findings filed; both update hops passed and written into the release notes; the todo "Decide how gadgets provide UI without a WebView" is decided, so the release does not ship without it.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
- Relates to: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md), the umbrella its gap todos hang on
- Relates to: [Check that each launcher memory cycle paints a different mascot](01M5NN8CDSGFF7YZX7YHM7371V-check-that-each-launcher-memory-cycle-paints-a-different-mascot.md), the open part of the memory check

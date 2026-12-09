---
title: "Run the person checks left after the GPUI release and the mascot-cycle check"
kind: chore
component: project
impact: high
origin: discussion
tags: [gpui-rewrite, accessibility, memory, testing]
---
# Run the person checks left after the GPUI release and the mascot-cycle check

The first GPUI release, 0.17.0, shipped on 2026-12-09 and no check below gated it. What remains are the person checks listed under Scope and the mascot-cycle check of the memory item. Several need Jakob at the machine, a second monitor, VoiceOver or a throwaway macOS user account, so they are scheduled by the lead because only one Torchsnap instance may run at a time (shared profile, `control.sock`, global hotkey). LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; PKG (waves 7), ARCH, REL (section 12 and 14), DOCS are the plan files named in the plan todo.

## Scope

What the code and the tests of the packages already cover is merged. These checks need Jakob at the machine, a second monitor, VoiceOver or a throwaway macOS user account, and they are scheduled one at a time because only one Torchsnap instance may run (shared profile, `control.sock`, global hotkey):

- **QA2 parity run with Jakob:** one walk through every flow against the React app (main checkout built from 0.16.0) for design sign-off, light and dark, including the launcher mascot against the old one, plus a second monitor with another scale factor (frame, icons, mascot size, level over fullscreen apps). Findings become fixes in the owning step or todos. Try the build with `cargo run -p torchsnap-app` or `just bundle` against a profile directory (`TORCHSNAP_PROFILE_DIR=<absolute temp dir>`) or after quitting the installed Torchsnap. Jakob decided on 2026-12-08 (asqr round 279) that his daily use of the betas counts as this sign-off for 0.17.0; no separate walk.
- **Person checks left by the packages.** Jakob ran a first round on 2026-11-17 with the release bundle (asqr 01M7MNTJ8E9CCWDS36KMPTW609). Passed: the tray menu with a real right click (Settings..., Quit Torchsnap, icon tint), a left click on the tray icon closing an open launcher, the launcher rows (an app with icon, a System Settings pane, Enter, the mascot info on double click), the welcome window on a fresh profile finished by the launcher shortcut, and installing a gadget by a Finder drop followed by "Restart now". On 2026-12-08 (asqr round 232) Jakob reported the tray and the DMG next to a 0.16 DMG in Finder as checked with 0.17.0-beta.4. Failed and filed as todos: Cmd+W in Settings, the recorder's commit timing, Reduce Motion, the console field style, the RefCell error on every launcher open, the missing hover emblem. None of the open checks gates 0.17.0 (Jakob, 2026-12-08, asqr round 279); they remain to be done after the release. Still open:
  - After Cmd+W on the only open window, typing goes to the previously frontmost app (Cmd+W closes Settings since 8a7c90f8).
  - A titled window from the Accessory app: typing into a text field, Cmd+W, Cmd+C/V/X/A. The Settings window has no text field to try this in today; a gadget settings page with a text item or the install review would do.
  - Shortcut recorder on two keyboard layouts.
  - Launch at login: switch it on, log out and in; the plist is the same `Torchsnap.plist` the Tauri build wrote.
  - Install: "Open With" of a `.torchsnap` file and a second launch with an archive argument. On Jakob's machine `.torchsnap` files belong to his installed 0.16 Torchsnap, so this needs the association changed for the test or a throwaway account.
  - Reduce Motion while the app runs (the app follows the OS setting live since ad28cde1): flip it in System Settings with the Settings window open and toggle a switch (the slide stops or starts without reopening the window); flip it with the launcher open and close the launcher (the fade follows); open the launcher from the tray after a flip; quit and start again with the setting on. With `RUST_LOG=debug` the log shows "accessibility display options changed" at each flip.
  - Launcher show without the borrow error (eec57415): the console shows no `RefCell already borrowed` row on opening the launcher, the launcher appears at its placed frame, the first frame is not visibly delayed, the fade-in is intact, and the window's bounds after the show match the frame.
  - Damaged settings (b4831a10), in a profile directory (`TORCHSNAP_PROFILE_DIR`): with an unparsable `settings.json`, Torchsnap starts on defaults, moves the file to `settings.json.broken-<YYYYMMDD-HHMMSS>` next to it, does not open the welcome, and the launcher shows "Settings were damaged and reset" with "Show file" (reveals the moved file in Finder) and "Dismiss". With a folder named `settings.json` the start fails instead: the alert "Torchsnap could not start" names the error chain and the log file, its button is "Quit", and a release build writes the reason to its log file (the path the alert names).
- **VoiceOver walk:** not before this release. Jakob parks it until about 1.0 (2026-12-08, asqr round 232); the todo "Walk Torchsnap with VoiceOver and fix what it reads wrong" keeps it.
- **Memory:** QA3 measured every window and the launcher cycles (about 23 MB idle, 47 to 58 MB open, launcher flat after 10 cycles; the experiment's launcher numbers were 165 MB visible against 279 MB for Tauri and 35 MB against 164 MB idle after a dismiss). What is left is the painted-mascot check of the todo "Check that each launcher memory cycle paints a different mascot".
- **R11 update rehearsals: dropped.** Jakob decided on 2026-12-08 (asqr round 232) not to rehearse the hop from 0.15 and 0.16 into 0.17 in a throwaway account. After the release, an installed 0.16 is updated by hand: the new app starts, settings, gadgets and databases are carried over, the login item points at an existing executable, no Gatekeeper prompt, the old process is gone. The hop from one GPUI build to the next passed with `just rehearse-update` on 2026-12-01.
- **A candidate release run end to end** with a signed, notarized DMG, and the Homebrew cask bump (todo "Update the Homebrew cask for the GPUI app").

## Done when

For 0.17.0 the gate is settled (asqr round 279): the betas count as the QA2 sign-off and no person check gates the release. After the release, done when the open person checks above are run and their findings filed.

The fourth condition, a decision on how gadgets provide UI without a WebView, is met: ADR 0035 (`cc272614`, 2026-11-20) decided it, and the plan todo "Finish the declarative gadget API and gadget UI rebuild" builds it in steps. Which of those steps the first GPUI release waits for is not recorded. As of 2026-12-01 the inline view and the clipboard history are built (the launcher scenes `launcher-inline-*`, `crates/torchsnap-builtin-gadgets/src/clipboard/view.rs`); the plan's only open step is the 1.0.0 declaration of the API.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
- Relates to: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md), the umbrella its gap todos hang on
- Relates to: [Check that each launcher memory cycle paints a different mascot](01M5NN8CDSGFF7YZX7YHM7371V-check-that-each-launcher-memory-cycle-paints-a-different-mascot.md), the open part of the memory check

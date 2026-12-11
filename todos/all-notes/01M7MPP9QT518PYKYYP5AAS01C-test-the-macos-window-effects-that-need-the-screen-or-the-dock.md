---
title: "Test the macOS window effects that need the screen or the Dock"
kind: chore
component: platform
status: needs-discussion
origin: review
tags: [gpui-rewrite, rewrite-review, macos, testing]
---
# Test the macOS window effects that need the screen or the Dock

`crates/torchsnap-platform/tests/panel.rs` checks every method of the macOS window services (`MacPanelOverlay`, `MacAuxiliaryWindow`, `MacAppActivation`, `MacScreens` in `crates/torchsnap-platform/src/macos/`) on unshown AppKit windows: the shadow, animation and deactivation flags, the three hidden buttons, both collection-behaviour flags, the `place` round trip, the close button, the Accessory policy, the two `ns_window` errors, screens, scale and cursor. Removing the matching line from the then single `window.rs` failed the matching check (mutation run on 2026-11-18).

Three effects stay without an unattended check, because each shows something on screen while Jakob may be at the machine.

## What remains

- `set_regular_activation(true)`: the Regular policy puts a Dock icon up. The check `set_regular_activation_true_selects_regular` exists but is manual. With the Regular arm turned into Accessory, every automatic check stays green.
- `MacPanelOverlay::show`: needs a window ordered front. The check `show_orders_front_and_leaves_the_app_visible_and_inactive` exists but is manual.
- `deactivate_app`: an inactive app has nothing to give up, and activating the app takes focus. The automatic check only proves the call returns and that `deactivate` exists on this macOS. With the call removed, every check stays green.

## Dock and menu bar effects (Show in Dock)

The "Show in Dock" setting (ADR 0004) has effects no unattended check can see, because they need the real system. Run each by hand with the switch in Settings > General:

- **Menu bar after switch-on.** With Settings in front, turn the switch on. The menu bar shows Torchsnap, Launcher, Edit and Window, and the Settings window stays the key window. The app deactivates and activates again a timer tick later (`dock::reactivate`); if the menu bar stays empty, that sequence needs a longer gap.
- **Menu bar after a launch with the switch on.** Start Torchsnap from Finder with `showInDock` on in `settings.json`: the menu bar shows. Start it at login (not active): the focus stays where it was.
- **Focus after switch-off.** Turn the switch off in Settings: the Dock icon and the Cmd-Tab entry go, the menu bar goes, and the Settings window stays key.
- **Reload.** Edit `showInDock` in `settings.json` while another app is in front: the icon appears or goes, and Torchsnap does not come to the front.
- **The Dock menu.** Right-click the Dock icon: Open Launcher and Settings, and Developer Tools while the console is on. Each item does what it says, also with no window open.
- **Dock-click reopen.** With no Torchsnap window visible, a click on the Dock icon shows the launcher. With Settings visible it only brings Settings forward.
- **Hide and the hotkey.** Press Cmd-H in Settings, then the launcher shortcut: the launcher shows (`MacPanelOverlay::show` unhides the app first). Repeat with another app's Hide Others. With the switch off, Cmd-H does nothing.
- **Menu bar items.** Cmd-H, Opt-Cmd-H, Show All, Services, About Torchsnap and Check for Updates from the menu bar; Cut, Copy and Paste from the Edit menu in the launcher's search field; Cmd-Q and Cmd-, are handled once. An update that becomes available while a menu is open does not break the menu.
- **The window-manager phase.** With the switch off, yabai (or a similar manager) still attaches to the Settings window after start; with it on, the Dock icon stays through the start without a flicker.

Run the manual checks by hand, with nothing else in front:

    TORCHSNAP_MANUAL_WINDOW=1 cargo test -p torchsnap-platform --test panel -- --ignored

## Open decision

Whether the Dock icon shown for an instant by the Regular flip is acceptable in an automatic check. If it is, `set_regular_activation_true_selects_regular` moves into the automatic set.

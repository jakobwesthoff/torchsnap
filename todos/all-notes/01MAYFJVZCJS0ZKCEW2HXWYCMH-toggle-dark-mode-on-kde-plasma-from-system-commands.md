---
title: "Toggle dark mode on KDE Plasma from System Commands"
kind: feature
component: gadgets
status: needs-discussion
origin: discussion
tags: [linux]
---
# Toggle dark mode on KDE Plasma from System Commands

System Commands gets a Linux version, and Toggle Dark / Light Mode is left out on KDE Plasma for now. The way we had tried there loses the user's own colour scheme. Plasma does have a dark mode that avoids this, found while writing this todo on 2026-12-28. It needs a test and a decision before we use it.

## What Plasma offers

Plasma switches between two global themes, one for light and one for dark. A global theme (KDE's name for the package is "look and feel") holds the colours, the icons, the window style and more. The user picks both in System Settings. Plasma 6.5 brought an automatic switch between them by the time of day, and Plasma 6.7 a dark mode switch in the applet for brightness and colour.

That switch (`DarkModeControl` in `applets/brightness/plugin/darkmodecontrol.cpp` of KDE's powerdevil, https://invent.kde.org/plasma/powerdevil/-/merge_requests/576) works like this:

- The group `KDE` of the file `kdeglobals` has three keys. `LookAndFeelPackage` is the theme in use. `DefaultLightLookAndFeel` and `DefaultDarkLookAndFeel` are the two the user chose. Without a value they are `org.kde.breeze.desktop` and `org.kde.breezedark.desktop`.
- Dark mode is on when `LookAndFeelPackage` equals `DefaultDarkLookAndFeel`.
- To switch, it runs `plasma-apply-lookandfeel -a <package>` with the other of the two.

So the user's themes are not lost: both are stored, and the switch only chooses between them.

## What we tried

On the test machine with KDE Plasma from `tools/linux-vm` (Fedora 45, 2026-12-28):

- `plasma-apply-colorscheme BreezeDark` changed the colours, and so did `plasma-apply-lookandfeel`, which changes more than the colours.
- Writing GNOME's setting `org.gnome.desktop.interface color-scheme` changed nothing there.

Reading the three keys and switching between them was not tried.

## Proposal

Do what KDE's own switch does: read the three keys with `kreadconfig6`, then run `plasma-apply-lookandfeel -a` with the other package. The command is offered where both tools exist and `org.kde.Shutdown` or another name of Plasma is on the session bus.

## Open questions

- Since which version does Plasma know `DefaultLightLookAndFeel` and `DefaultDarkLookAndFeel`? What does the command do on an older one?
- What happens to a user who changed single parts of the theme, such as only the colours or the icons? A forum post says the switch resets the icon theme (https://discuss.kde.org/t/proposal-quick-settings-light-dark-toggle-should-not-reset-icon-theme/39393). KDE's own switch has the same effect, so it may be acceptable.
- What happens while the automatic switch by the time of day is on? `plasma-apply-lookandfeel` has an option `--keep-auto` that a KDE bug report names (https://bugs.kde.org/show_bug.cgi?id=509885). KDE's own switch does not pass it.

## Done when

- The switch is tried on the test machine: with the default themes, with own ones, with a changed icon theme and with the automatic switch on.
- The user has decided whether resetting single parts is acceptable.
- Toggle Dark / Light Mode is listed on KDE Plasma, or `docs/research/system-commands.md` says why not.

## Relations

- Relates to: [Add system commands on Linux](01M5Q6BWVG919KRWNQXR2T033N-add-system-commands-on-linux.md), which leaves this command out

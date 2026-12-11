---
title: "Decide whether system settings panes for missing hardware are hidden on Linux"
kind: investigation
component: platform
status: needs-discussion
origin: discussion
tags: [linux, ux]
---
# Decide whether system settings panes for missing hardware are hidden on Linux

Raised while designing the System Settings gadget for Linux (step 4 of the
Linux port, 2026-12-11). The gadget lists GNOME's settings panes from their
`.desktop` files (category `X-GNOME-Settings-Panel`). Those files do not
say whether the hardware behind a pane exists, so the launcher offers
panes such as Wi-Fi, Printers or Wacom Tablet on a machine without that
hardware. GNOME Settings itself hides them at run time.

## Context

GNOME Settings decides per pane in its own code (for example by asking
NetworkManager for a Wi-Fi device); nothing in the desktop entry carries
that. macOS shows all panes the system lists, so there is no rule to copy.

## Options

- Keep listing every pane. Opening one for missing hardware shows GNOME's
  own empty page. No work.
- Check a few known panes against a cheap source (for example
  `/sys/class/ieee80211` for Wi-Fi, a CUPS socket for printers). One small
  rule per pane, GNOME-specific.
- Leave it to the desktop: ask GNOME Settings through D-Bus which panels
  it shows, if it exposes that.

## Open questions

- Is listing a pane for missing hardware a real annoyance, or rare enough
  to leave?
- How much per-pane code is acceptable under the rule of generic handling
  for rare cases?

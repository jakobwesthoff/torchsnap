---
title: "Evaluate further gadget ideas beyond the initial set"
kind: investigation
component: gadgets
horizon: someday
---

# Evaluate further gadget ideas beyond the initial set

Brainstorm and evaluate additional gadget ideas beyond the initial
set. Consider what makes a launcher truly indispensable for daily
use.

## Gadget ideas to evaluate

The emoji picker (`gadgets/app-torchsnap-emoji-picker`) and the system commands (sleep, restart, shutdown, lock screen, empty trash; `crates/torchsnap-builtin-gadgets/src/system_commands/`) were on this list and are built. So are the dictionary gadget (`gadgets/app-torchsnap-dictionary`, German and English words from the Ding word list) and the calendar gadget (`gadgets/app-torchsnap-calendar`, a month view with ISO week numbers). A calculator gadget exists too, but it does no currency or unit conversion, so that idea stays. The calendar shows no events, so the events idea stays.

- **File search**: Index and search files by name (like macOS
  Spotlight). Integration with `mdfind` on macOS, `locate`/`fd` on
  Linux, Windows Search on Windows.
- **Snippet manager**: Store and search text snippets, paste into
  active app. Synced across devices?
- **Color picker/converter**: Convert between hex, rgb, hsl. Show
  color preview swatch.
- **SSH connections**: List and connect to saved SSH hosts from
  `~/.ssh/config`.
- **Docker/container management**: List running containers,
  start/stop/restart.
- **Git repositories**: Index local git repos, open in editor or
  terminal.
- **Password manager integration**: Search 1Password/Bitwarden
  entries, copy passwords (via CLI tools). Research on reaching
  1Password from Rust: [1password-integration.md](_assets/01KMH0DSPAR1GGA0AHH1PYP356-evaluate-further-gadget-ideas-beyond-the-initial-set/1password-integration.md).
- **Timer/stopwatch**: Quick `timer 5m` to start a countdown.
- **Notes/scratch pad**: Quick capture for fleeting thoughts,
  searchable later.
- **Screen capture**: Screenshot region, window, or full screen.
  OCR on captured text?
- **AI assistant**: Send query to LLM, show response inline.
- **Music control**: Play/pause, skip, show now playing.
- **Upcoming events**: Show upcoming events, quick event creation.
- **Currency/unit converter**: `100 usd to eur`, `5kg to lbs`.
- **Process manager**: List processes by CPU/memory, kill processes.
- **Bookmarks**: Search browser bookmarks across Chrome/Firefox/Safari.

## Evaluation criteria

- How frequently would a user reach for this?
- Can it provide results fast enough (<100ms)?
- Does it need persistent background state?
- Platform-specific complexity?
- Privacy/security implications?
- Does it overlap with an OS-level feature?

## Revisit when

No trigger known; reconsider at the next sweep.

## Relations

- Relates to: [Search and display system contacts in the launcher](01KMH0DSPAR1GGA0AHH1PYP352-search-and-display-system-contacts-in-the-launcher.md), a gadget idea listed above
- Relates to: [Switch to running application windows from the launcher](01KMH0DSPAR1GGA0AHH1PYP355-switch-to-running-application-windows-from-the-launcher.md), a gadget idea listed above

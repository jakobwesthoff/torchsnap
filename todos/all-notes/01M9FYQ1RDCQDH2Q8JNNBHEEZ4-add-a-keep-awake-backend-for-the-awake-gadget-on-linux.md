---
title: "Add a keep-awake backend for the Awake gadget on Linux"
kind: feature
component: gadgets
status: needs-discussion
origin: discussion
tags: [linux]
---
# Add a keep-awake backend for the Awake gadget on Linux

The Awake gadget starts and stops a session that keeps the system from sleeping, through a pluggable backend. The only backend drives Amphetamine on macOS (`gadgets/awake/src/backend/`). The first Linux release hides the gadget. This todo is the backend that brings it back on Linux. Decided 2026-12-10, Jakob: it becomes its own todo.

## Options

- `systemd-inhibit`.
- The portal `Inhibit` interface.

## Open questions

- Which of the two, and whether the choice depends on the desktop. Neither was tried.

## Relations

- Relates to: [Hide the Awake gadget on Linux](01M9FYQ1KS4SPCB9MZJSMJVQ5A-hide-the-awake-gadget-on-linux.md)

---
title: "Add a keep-awake backend for the Awake gadget on Linux"
kind: feature
component: gadgets
status: needs-discussion
origin: discussion
tags: [linux]
---
# Add a keep-awake backend for the Awake gadget on Linux

The Awake gadget starts and stops a session that keeps the system from sleeping, through a pluggable backend. The only backend drives Amphetamine on macOS (`gadgets/app-torchsnap-awake/src/backend/`). On Linux the gadget is hidden (its manifest says `platforms = ["macos"]`). This todo is the backend that brings it back on Linux. Decided 2026-12-10, Jakob: it becomes its own todo.

## Options

- `systemd-inhibit`.
- The portal `Inhibit` interface.

## Open questions

- Which of the two, and whether the choice depends on the desktop. Neither was tried.

## Relations

- Relates to: [Call Amphetamine directly in the awake gadget instead of through a backend trait with one implementation](01M8MKGX7EWH0WG39HHYH6VMMM-call-amphetamine-directly-in-the-awake-gadget-instead-of-through-a.md), which would remove the backend trait this one needs

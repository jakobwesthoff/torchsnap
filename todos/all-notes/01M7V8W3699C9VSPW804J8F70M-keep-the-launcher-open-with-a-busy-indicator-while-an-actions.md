---
title: "Keep the launcher open with a busy indicator while an action's background work runs"
kind: improvement
component: ui
horizon: someday
origin: discussion
tags: [ux, gpui-rewrite]
---
# Keep the launcher open with a busy indicator while an action's background work runs

From the gadget UI design round 2 (2026-11-20). Today, when an action
such as `awake 1h` or joining a ZeroTier network needs time, the
launcher waits, frozen, until the work is done and then closes. From the
step that moves gadget work into background tasks (R3 of the gadget API
plan) the maintainer decided to start with the simpler behaviour: the
launcher closes at Enter, and an error goes only to the gadget's
console. He asked for this todo to do it "better" later.

## Goal

The launcher stays open while the action's work runs and closes when it
is done; an error shows in the footer line with the gadget's name. This
is today's behaviour without the freeze.

## Proposal

From the architecture review (finding F14): while a gadget-scope request
that inherited the stamp of a result's action is pending, the launcher
shows the busy indicator on the result list after 150 ms, with the
gadget named in the footer. It ends with the task's effects, the
stamp's expiry (10 s) or the user's next input. If the user types
meanwhile, the launcher stays open, the work still finishes, and a
failure shows in the footer line. It needs host state for "a stamped
gadget-scope request is running", which R3 does not build. Design:
`plans/gadget-ui2/architecture.md` in the GPUI rewrite logbook, open
point O4 and section 6.6, until it becomes an ADR.

## Revisit when

The gadget-scope async step (R3) has landed and the closing at Enter
feels wrong in use.

## Relations

- Relates to: [Add async work and subscriptions at gadget scope and remove the blocking imports](01M7V7SY82HR2026EYVXNQ19X6-add-async-work-and-subscriptions-at-gadget-scope-and-remove-the.md), where the simpler behaviour lands

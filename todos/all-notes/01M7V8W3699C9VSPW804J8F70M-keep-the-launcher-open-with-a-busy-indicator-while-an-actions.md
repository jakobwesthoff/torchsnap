---
title: "Keep the launcher open with a busy indicator while an action's background work runs"
kind: improvement
component: ui
horizon: someday
origin: discussion
tags: [ux, gpui-rewrite]
---
# Keep the launcher open with a busy indicator while an action's background work runs

From the gadget UI design round 2 (2026-11-20). Before step R3 of the
gadget API plan, an action such as `awake 1h` or joining a ZeroTier
network froze the launcher until its work was done and then closed it.
R3 (merged) moved that work into tasks with the simpler
behaviour the maintainer decided to start with: the action answers
`dismiss` at once and runs its work with `Cmd::run`, so the launcher
closes at Enter and an error goes only to the gadget's console. He asked
for this todo to do it "better" later.

## Today, after R3

Read on 2026-11-20 (`6a1320a5`) and again on 2026-12-05:

- awake: `Cmd::batch([Cmd::dismiss(), Cmd::cancel(PROBE_TASK), work])`
  where `work` is a `Cmd::run` (`gadgets/app-torchsnap-awake/src/lib.rs`, test
  `starting_a_session_dismisses_at_once_and_runs_the_script_in_a_task`).
  zerotier does the same for a membership change
  (`gadgets/app-torchsnap-zerotier/src/lib.rs`, `change_membership`, with `Cmd::task` for the work).
- A background call's `dismiss` and `show-message` reach the launcher
  through `crates/torchsnap-app/src/windows/launcher/gadget_effects.rs`
  (`apply`), only while the launcher is visible and only with the stamp
  of the latest interaction (`InteractionCounter`,
  `crates/torchsnap-app/src/interaction.rs`). A `show-message` there
  already shows in the footer with the gadget's name. Once the action
  has dismissed, the effects of the finished task are dropped.
- A stamp lends itself to the requests it caused for
  `UserStamp::TTL`, 30 minutes
  (`crates/torchsnap-gadget-services/src/host_api/user_stamp.rs`); an open or
  a clipboard write only for 30 s (`ACTIVATION_WINDOW`, ADR 77).

## Goal

The launcher stays open while the action's work runs and closes when it
is done; an error shows in the footer line with the gadget's name. This
is the behaviour before R3 without the freeze.

## Proposal

From the architecture review (finding F14): while a gadget-scope request
that inherited the stamp of a result's action is pending, the launcher
shows the busy indicator on the result list after 150 ms, with the
gadget named in the footer. It ends with the task's effects or the user's
next input. The review also named the stamp's expiry, 10 s then and 30
minutes now, which is too long to end an indicator, so the time limit is
to be chosen anew. If the user types
meanwhile, the launcher stays open, the work still finishes, and a
failure shows in the footer line. It needs host state for "a stamped
gadget-scope request is running", which R3 does not keep, and a rule
for typing meanwhile: a key moves the stamp counter, so `gadget_effects`
drops the task's later `dismiss` and `show-message`. The gadgets would
then stop returning `dismiss` from the action and return it from the
task instead. Design: open point O4 and section 6.6 of the gadget UI architecture document attached to the todo "Finish the declarative gadget API and gadget UI rebuild", until it becomes an ADR.

## Revisit when

Closing at Enter feels wrong in use, now that R3 has made it the
behaviour.

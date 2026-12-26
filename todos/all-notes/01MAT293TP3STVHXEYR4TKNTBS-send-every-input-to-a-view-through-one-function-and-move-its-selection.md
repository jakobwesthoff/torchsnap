---
title: "Send every input to a view through one function and move its selection through one method"
kind: refactor
component: ui
origin: review
tags: [cleanup, simplification]
---
# Send every input to a view through one function and move its selection through one method

Three functions of the launcher send an input to the open view, and three more note that the user moved its selection. Each repeats the steps by hand, and the copies have drifted apart. This comes from the cleanup review of 2026-12-26. Two reviewers found it independently. It was read in the code and not tried.

## What is there now

All in `crates/torchsnap-app/src/windows/launcher/view.rs`:

- `send_view_query`, `set_view_query` and `send_held_selection` each call the port's `send` and then `open.outstanding.sent(..)`. On 2026-12-26 only the first also started the timer of the busy bar, which was reported as a bug of its own.
- `set_view_query`, which runs when the gadget sets the query, does not clear `open.remembered` and writes no `QuerySent` to the view trace. `send_view_query` does both.
- `move_view_selection`, `focus_moved_view_selection` and `select_view_actionable` repeat the same block: count the input, clear `remembered` and `initial_for`, set `selection_moved`, reset `preview_dismissed`, tell the gadget, redraw.

## Target shape

- `Launcher::send_to_view(input, stamp, cx)` sends, records the input as outstanding and starts the busy timer when nothing was outstanding before. All three senders use it.
- `OpenedView::take_query(..)` holds what a new query changes in the view's state.
- `OpenedView::user_moved_selection(now)` holds the block of the three selection functions.

This removes about 50 lines.

## What to watch out for

- `move_view_selection` clears the remembered item even when the step moves nothing. `select_view_actionable` clears it before it looks for the path, and counts as an input only when the path exists. Keep both.
- `select_asked`, the selection a gadget asks for, differs on purpose and stays out.
- Decide for `set_view_query` whether a query set by the gadget should forget the remembered item. Write a test for the answer first. The trace line can simply be added.

## Tests and done

The `Effect::SetQuery` tests, the busy tests and the tests of the remembered item in `view_session_tests.rs` hold the behaviour. It is done when `outstanding.sent` has one caller outside the tests.

## Against it

The differences between the copies are small and partly wanted, so the shared method needs care to not flatten them.

Effort: small.

## Relations

- Relates to: [Hold a view's actions back by the actionable's table entry instead of comparing subtrees of painted trees](01M8MK4PNC3MDWQMW46D0EGZ29-hold-a-views-actions-back-by-the-actionables-table-entry-instead-of.md). Do this one first, since that todo changes the rule inside the repeated block.
- Relates to: [Move the windows state and repeated patterns into shared models and components](01M8755VZ3A4HH7TKYNN7JTA7V-move-the-windows-state-and-repeated-patterns-into-shared-models-and.md), which lists the order of all cuts in the launcher.

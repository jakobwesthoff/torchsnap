---
title: "Hold a view's actions back by the actionable's table entry instead of comparing subtrees of painted trees"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, security]
---
# Hold a view's actions back by the actionable's table entry instead of comparing subtrees of painted trees

When a gadget changes what the selected entry of its view shows or runs just before the user presses Return, the launcher holds the action back for 400 ms and asks for a second press. That protection is right. How it is built is heavy: the launcher keeps the last painted tree beside the last received one, walks both to the selected node by path and compares the two subtrees for equality, tracks five timestamps and flags, and does the same subtree comparison again for a waiting confirmation, which stores a clone of the subtree it asked about. The host already keeps, per tree version, a table of what each actionable runs and is called. Comparing two entries of that table gives the same protection with far less state.

## Finding

`crates/torchsnap-app/src/windows/launcher/view.rs` (the line numbers below are from 2026-11-29 and have drifted by 10 to 70 lines; find items by name. On 2026-12-05 `user_input` is at 457, `in_dwell` at 499, `node_at` at 540):

- State in `OpenedView`: `painted: Option<(u64, Arc<ViewTree>)>` (line 207) beside `tree` (164), `selected_changed: Option<(String, Instant)>` (212), `last_change: Option<(Instant, bool)>` (215), `input_at` (217), `host_moved` (221).
- `OpenedView::paint` (395 to 418) runs from `Launcher::render` through `paint_view` (1656). For each new version it finds the selected node in the tree painted before and in the new one with `node_at` and compares them (`node_at(&before.tree, &host) != node_at(&tree.tree, &host)`, line 413).
- `node_at` (468 to 515): a recursive walk that rebuilds the path string of every node on the way and matches all twelve primitive kinds. `Primitive: PartialEq` then compares the whole subtree, texts and looks included.
- `in_dwell` (428 to 441) combines `host_moved`, `last_change`, `selected_changed` and `input_at`.
- `host_moved` is set in three places (1161, 1191, 1394) and cleared by `user_input` (388), which nine handlers call.
- The confirmation: `ConfirmTarget::ViewActionable { version, path, shown: Primitive }` holds a clone of the actionable's subtree (1481 to 1487, with a default `div` when the node is not found), and `confirmation_holds_on_painted` (1678 to 1690) and the update handler (1167 to 1182) compare it against new trees with `node_at` again.
- The result list's version of the same rule is two fields and one function: `rows_changed_at`, `inline_changed_at` and `same_row` (`mod.rs:170-176, 381-388, 1064-1075`), which compares source, id, title, subtitle and actions.

The host's table: `ViewTree::actions.actionables` maps a host path to an entry with the actionable's `key`, `label`, `actions` and `disabled` (`view.rs:295-301` reads it; `tree.actions.action(host, slot)` at 1441). The host runs the command its table holds for the version and path, never the tree's (`ViewOwner` in `views/owner.rs`).

## Why it is worth less than it costs

The threat is a gadget that swaps what Return does under the user's finger. What Return does is the entry's actions; what the user reads as its name is the entry's label. Both are in the table. A subtree comparison also fires on changes that are no threat (a relative time's text, a progress bar inside a row, a hover-independent look), so a row with a ticking timer in it would hold Return back on every update, which is the opposite of what the rule wants ("a tree that left it as it was, such as a timer's tick, keeps it" is the comment at 1164). And it misses nothing the table catches.

The cost: a second `Arc<ViewTree>` kept alive, a tree walk per painted version and per update while a confirmation waits, a cloned subtree in the confirmation, `Primitive: PartialEq` as a requirement on every props type, and a rule nobody can state in one sentence (the doc of `in_dwell` needs nine lines).

## Proposal

- The dwell compares table entries: when a gadget-made update arrives, compare `actions.actionables.get(selected_host)` of the old and the new tree (key, label, actions, disabled). Different, or gone, starts the 400 ms. `selected_changed` becomes a plain `changed_at: Option<Instant>` as in the result list; `node_at` goes.
- The comparison happens when the update arrives (`apply_view_message`), not at paint. Then `painted` is only the version number the host needs for `report_painted`, not a second tree, if clicks can run on the shown tree's version. Check `click_view_actionable` (937 to 941), which today accepts the painted or the shown version.
- The confirmation keeps the entry it asked about (`ActionableEntry`), not a subtree, and ends when the entry at its path differs.
- `host_moved` stays as it is: a `select` or a vanished key is a different event from a changed entry.

What it loses: a gadget that keeps the label and the actions of the selected entry but changes its picture or its subtitle under the user no longer triggers the second press. The command that runs is the same one the user was about to run, so nothing is run that they did not choose; they may have chosen it for a subtitle that changed. If that matters, add the entry's visible title text to the table and compare it too, which is still a table lookup.

## Effort and risk

Medium. `view_session_tests/` tests the dwell, mostly in `activation_tests.rs`; the cases that change the look only must be re-decided. The spec and the docs site (https://docs.torchsnap.app/development/gadget-ui/views/) describe the dwell to authors.

## To assess

- Is "same label, same actions" the right identity of an entry for this rule, or must the row's text count?
- Can `painted` shrink to a version number?
- Should the result list and the view share one `changed_just_now` helper once both compare entries?

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: medium.
- Holds (`user_input` has 7 callers, not nine; the entry also has `item`). Compare key, label, actions and disabled, as proposed; if Jakob wants a changed subtitle to hold Return too, add the entry's title text to the table, still a lookup.

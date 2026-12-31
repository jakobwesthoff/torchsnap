---
title: "Tick the relative times of a tree from one timer of its owner instead of an entity per time node"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, performance]
---
# Tick the relative times of a tree from one timer of its owner instead of an entity per time node

Every `time` primitive with the relative style ("5 min ago") is drawn as a GPUI entity of its own, `LiveTime`, kept in keyed state under the node's path, with its own 60 second timer task. A list of clipboard entries with a relative time in each subtitle makes one entity and one timer per visible row, and the renderer updates each entity in every frame. One timer per tree, owned by whoever draws the tree, redraws all of them at once and lets a `time` be plain text like the other two styles.

## Finding

`crates/torchsnap-ui/src/primitive/time.rs`:

- Lines 42 to 45: the `Date` and `DateTime` styles format `owner.now()` and return text.
- Lines 46 to 58: the relative style builds `Rc<dyn Fn() -> Now>` from a clone of the owner, takes `window.use_keyed_state(context.part("time"), ..)` and calls `label.update(cx, ..)` to write the new `unix_seconds` and the new closure into the entity, for every relative time node, in every frame.
- Lines 61 to 104: `LiveTime` with `_tick`, a task that loops on a 60 second timer and notifies itself.
- The closure holds an `Rc` of the frame's owner. For a view that is the `ViewOwner` with its selection maps, the frame's pictures and the `Arc<ViewTree>`; the entity keeps the owner of the last frame that drew it alive until the next frame replaces it.

Where it multiplies: the kit's `list_entry` takes `Subtitle::Time` (`gadgets/ui-kit/src/components/list_entry.rs`), which the clipboard history uses for every row (`row` in `gadgets/app-torchsnap-clipboard-manager/src/view.rs`). A page of rows plus the overscan of `collection.rs` (200 points each side) is about 15 to 20 entities with a timer each; each timer fires at its own phase, so the list redraws piecemeal over the minute.

The spec names this as the example for when a primitive gets an entity ("such as a relative time that redraws as it ages"), so it is a decision, not an accident.

## Why it is worth less than it costs

The case is "a relative time stays current while the view stays open". That needs one redraw of the tree per minute. It does not need per-node state: the text is a pure function of `unix_seconds` and `now`. The entity costs a keyed-state lookup, an entity update and an `Rc` clone per time node per frame, a timer per node, and the special case in the spec. It also makes `time` the only leaf whose element is a view, which is why its hover and pressed colours had to be threaded around it (`with_pointer_colours` on the frame).

## Proposal

- `time::render` formats every style from `owner.now()` and returns text. `LiveTime` goes.
- The owner of a tree redraws once a minute while its tree holds a relative time. For the launcher: one task in `OpenedView` (and one for the inline view), started when a tree with a relative time is taken up (`tree.walk` already runs per tree for the icons, `views::owner::tree_icons`), which calls `cx.notify()` every 60 seconds. The settings stats tree and the result rows hold no relative time today.
- Simplest variant: `TreeElement` itself asks for the redraw with one keyed timer for the whole tree when its walk met a relative time, so no owner has to remember it.

What it loses: nothing a user sees. All relative times of a view then change in the same frame, which is the better look.

## Effort and risk

Small. Tests in `primitive/tests.rs` that advance the clock by a minute and expect the label to change must drive the new timer. Update the "State" paragraph of `docs/spec/gadget-ui.md`.

## To assess

- Timer in the owner or in `TreeElement`? I prefer `TreeElement`: one place, and an owner cannot forget it.
- Is a one-minute redraw of a whole view tree acceptable for a view with 2 000 nodes? It is one frame per minute.

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do, with the timer in `TreeElement`. Effort: small.
- Holds. One timer per tree also makes every relative time of a view change in the same frame.

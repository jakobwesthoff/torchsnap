---
title: "Hold a tree's text in shared strings so a frame does not copy every text twice"
kind: improvement
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, performance]
---
# Hold a tree's text in shared strings so a frame does not copy every text twice

The renderer draws every `text` node with
`SharedString::from(props.text.clone().into_string())`: it clones the
node's `String` and then copies it again into GPUI's `SharedString`, in
every frame. A tree may hold 512 KiB of text, and while anything in the
launcher animates (a spinner, a pulsing placeholder, a sliding progress
bar) every frame re-renders the whole tree. The kit's `Line` and `Block`
wrap a `String`; wrapping an `Arc<str>` would make each frame's handover
a reference count.

## Finding

- `crates/torchsnap-ui/src/primitive/text.rs` line 58 and
  `primitive/collection.rs` (section titles, `style_title`'s caller): `clone()` of the
  `String`, then `SharedString::from(String)`.
- GPUI's `SharedString` at rev `2ef6b6b4` wraps a `SmolStr`
  (`crates/gpui_shared_string/gpui_shared_string.rs` line 15);
  `From<String>` (line 158) moves the bytes into a new heap `Arc<str>`
  for any text over 23 bytes, while `From<Arc<str>>` (line 172) keeps
  the `Arc`.
- `gadgets/ui-kit/src/text.rs` lines 112 and 161: `pub struct
  Line(String)`, `pub struct Block(String)`.
- Why every frame: `Window::request_animation_frame` notifies the view
  being drawn (`crates/gpui/src/window.rs` line 3327), and
  `with_animation` calls it every frame (`elements/animation.rs` lines
  374 and 507). The view being drawn is the `Launcher` entity, which
  renders the whole view tree; nothing in the app uses GPUI's cached
  views (`rg '\.cached\(' crates` finds only image cache keys).

## Why it is worth less than it costs

The copies serve nothing: the tree is immutable once decoded, and it is
already shared with the owner as an `Arc<Primitive<A>>`. The cost is two
allocations and two copies per text node per frame, up to 1 MiB of
copying per frame for a tree at the text cap, at the display's rate
while it animates. Small beside text layout, but it is work the frame
need not do, and it grows with exactly the trees the text cap was
measured on.

## Proposal

- `Line(Arc<str>)` and `Block(Arc<str>)` in the kit (the kit stays
  GPUI-free), and the renderer passes `SharedString::from(Arc::clone(..))`.
  Serde reads and writes them as strings as now.
- Look at the other per-frame copies of the same kind while there:
  labels turned into `String` for accessibility in the renderer
  (`overlay.rs` line 75) and in the launcher's per-frame reads
  (`view.rs` lines 313, 347).
- Alternative: leave it until a profile shows it. The renderer's own
  per-frame work (owner maps, stop walks; see the todos on `ViewOwner`
  and the stop walk) likely costs more.

## Effort and risk

Small. A type change inside `Line` and `Block`; `into_string` callers
change to `to_string` or take the `Arc`. No wire or pixel change.

## To assess

- Worth doing now, or only with a profile of a view at the text cap
  with a spinner showing?
- Should the launcher draw the view panel as a cached view (GPUI's
  `Entity::cached`) so an animation elsewhere in the card does not
  re-render the tree at all? That needs the view panel as an entity of
  its own with a definite size, which the card's height gives.

Found by Opus in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Effort: small.
- Holds. The larger per-frame costs it names (owner maps, stop walks) are gone: the keyboard caches the selection maps and holds the kit's walk. Do this after one measurement of a view at the text cap with a spinner, so the change is judged by a number.

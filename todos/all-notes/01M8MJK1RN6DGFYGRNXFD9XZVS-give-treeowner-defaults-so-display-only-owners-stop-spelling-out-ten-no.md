---
title: "Give TreeOwner defaults so display-only owners stop spelling out ten no-ops"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, api-design]
---
# Give TreeOwner defaults so display-only owners stop spelling out ten no-ops

`torchsnap_ui::primitive::TreeOwner` has eleven methods, nine of them
without a default. Seven types implement it, and five of those only show
a tree: they write out empty `run`, `dismiss`, `open_link` and `pointed`
bodies, `None` for `selected_index` and `document`, `Failed` for the
pictures and `SystemClock.now()` for the time. About 200 lines across the
app restate "this owner runs nothing". The owner's `disabled` field is a
second instance of the same pattern: every owner returns `false`, and the
renderer ORs in the node's own flag.

## Finding

- The trait: `crates/torchsnap-ui/src/primitive/mod.rs` lines 74 to 140.
  Only `reveal` and `modal_area` have defaults.
- Display-only owners, each implementing all nine required methods,
  mostly as no-ops:
  - `StatsOwner`, `crates/torchsnap-app/src/windows/settings/page_view.rs`
    lines 80 to 140 (it parses markdown itself; everything else is empty);
  - `RowOwner`, `crates/torchsnap-app/src/shared/launcher_parts/result_row.rs`
    lines 185 to 228 (only `actionable_state` and `icon_image` carry data);
  - `WaitingOwner`, `crates/torchsnap-app/src/windows/launcher/view_panel.rs`
    lines 100 to 145 (everything empty);
  - `InlineOwner`, `crates/torchsnap-app/src/windows/launcher/view_owner.rs`
    lines 311 to 368 (pictures, markdown and `selected`; the rest empty);
  - `StoryHost`, `crates/torchsnap-ui/tests/visual/stories/primitives.rs`
    lines 45 to 95.
- `ConfirmOwner` (`windows/launcher/confirm.rs` lines 269 to 321) runs and
  dismisses, and still writes out four no-ops for list, image, icon,
  markdown and link.
- `ActionableState::disabled` (`primitive/mod.rs` line 68): every owner
  above and `ViewOwner` (`view_owner.rs` line 259) return `disabled:
  false`; `actionable.rs` line 41 does `state.disabled |= props.disabled`.
  No owner decides disabled; the tree does. `rg 'disabled: false'` in the
  app shows the six sites.

- On the side: `StatsOwner::document` (`page_view.rs` lines 118 to 124)
  parses the markdown source anew on every call, which is every frame
  the settings page draws (`Some(Arc::new(torchsnap_markdown::parse(source)))`).
  The view owners take a document the host parsed once per tree. A
  default `document` that parses should cache by path, or the stats tree
  should come with its documents parsed as a view tree does.

## Why it is worth less than it costs

The case served is "an owner must think about every callback". For a
display-only tree with no stops (`no_stops()`), there is nothing to think
about: the renderer cannot reach `run`, `dismiss`, `open_link` or
`pointed` with no actionable, overlay or link drawn, and the tree checks
(stats, placeholder and inline content are display only) already refuse
the nodes that would call them. Each new display use (the planned
settings `view` item, more placeholders) adds another forty-line block.

## Proposal

- Give the trait defaults: `run`, `dismiss`, `open_link`, `pointed` do
  nothing; `actionable_state` is the default state; `selected_index` and
  `document` are `None`; `image` and `icon_image` are `Picture::Failed`;
  `now` is the system clock. The interactive owners (`ViewOwner`,
  `ConfirmOwner`) keep overriding what they serve.
- Drop `disabled` from what the owner returns: keep it in the renderer's
  `Context` state only, set from `props.disabled`. `ActionableState` then
  has `selected` and `focused`, or the owner returns two bools.
- Alternative: split the trait into a display part (pictures, documents,
  time, selection) and an interactive part (run, dismiss, links, pointer)
  with an `Option<Rc<dyn Interactive>>`. More types; the defaults reach
  the same with less.

What is lost: the compiler no longer forces a new owner to decide on
`now` or `image`; a missed override shows a failed picture or the system
clock rather than a build error. For the two interactive owners the
tests catch that.

## Effort and risk

Small. A mechanical edit of seven impls and one struct; no pixels change.
Check `cargo doc` links that name `ActionableState::disabled`, and the
look tests that set `disabled` through the owner (`primitive/tests.rs`).

## To assess

- Defaults on the trait, or a split into display and interaction?
- Should `now` default to `SystemClock`, or stay required so tests do
  not pick up a wall clock by accident?

Found by Opus in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do, with defaults on the trait (not the split). Effort: small.
- Holds, numbers slightly off: the trait has 12 methods, 10 required; three more test impls in `primitive/tests.rs` (`TestHost`, `ByPath`, `KeyboardHost`) change too. Only two owners write `disabled: false` explicitly, the rest use the default; no owner ever sets it, so dropping `disabled` from the owner holds.
- Keep `now` required, as the todo's second question suggests: a test that silently takes the wall clock is worse than one more line per owner.
- Include the `StatsOwner::document` fix (it parses the markdown on every frame of the settings page). Do before the queued settings view item `01M8D9K4ED`, which adds another display owner.

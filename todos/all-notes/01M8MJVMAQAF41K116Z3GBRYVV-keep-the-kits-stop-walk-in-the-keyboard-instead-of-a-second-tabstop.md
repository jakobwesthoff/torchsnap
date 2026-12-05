---
title: "Keep the kit's stop walk in the keyboard instead of a second TabStop enum and maps rebuilt beside it"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification]
---
# Keep the kit's stop walk in the keyboard instead of a second TabStop enum and maps rebuilt beside it

The kit's walk (`torchsnap_ui_kit::stops::Stops`) yields each stop with
everything the keyboard needs: member paths with their keys, a
collection's `total`, `offset` and rows. The renderer turns it into a
second enum, `torchsnap_ui::primitive::stops::TabStop`, that drops the
member keys and the rows, and `Keyboard::settle` then walks the kit's
result a second time to rebuild exactly that dropped data into two side
maps. Around it sit a re-walk of the whole tree for the field's scroll
target, a per-frame overlay walk that copies the kit's rule, a pass-
through wrapper and two methods that do the same thing.

## Finding

- Two enums for one stop: `Stop`/`Group`/`Member`/`Collection` in
  `gadgets/ui-kit/src/stops.rs` lines 66 to 120, and `TabStop` in
  `crates/torchsnap-ui/src/primitive/stops.rs` lines 35 to 63, converted
  by `tab_stops_of` (lines 96 to 132). The only addition of `TabStop` is
  that a markdown stop becomes one `Link` per link, counted from the
  parsed document.
- `Keyboard::settle` (`primitive/keyboard.rs` lines 145 to 226) calls
  `Stops::of`, converts with `tab_stops_of`, and then loops over the kit's
  stops again (lines 155 to 171) to fill `keys: HashMap<path, key>` and
  `collections: HashMap<path, Collection>`, the member keys and row keys
  `TabStop` threw away. Every later lookup (`settle_group`, `select_key`,
  `restore`, `select_member`) goes through `self.keys.get(member_path)`
  instead of the member it already had.
- `stops::key_path_of(path, &self.root)` is recomputed, as a new
  `String`, for every stop on every read: `current`, `selected_members`,
  `selected_rows`, `reveals`, `select_key`, `restore`, `step_rows`. The
  launcher calls `selected_members`, `selected_rows` and `reveals` for
  each frame's `ViewOwner` (`view.rs`). The kit's walk computes the same
  key path in `claim_key_path` and throws it away.
- `ViewKeyboard::settle` (`windows/launcher/view_keyboard.rs` line 73)
  calls `stops::scroll_from_field`, which runs `Stops::of` on the same
  tree a second time for the one field the first walk already returned
  (`Stops::scroll_from_field`).
- `stops::shows_overlay` (`primitive/stops.rs` lines 78 to 93) restates
  the kit's rule of where an overlay counts, "so it looks only where the
  walk takes an overlay as one; the shared cases test that the two
  agree". It runs per frame in `TreeElement::render`. Per frame the
  renderer also runs `tabgroup_is_stop` (`ui-kit/src/stops.rs` line 170,
  called from `primitive/tabgroup.rs` line 37), a sub-walk per tabgroup.
- `stops::key_path_of` (`primitive/stops.rs` lines 146 to 148) only
  forwards to `torchsnap_ui_kit::path::key_path_of`.
- `Keyboard::restore(key_path, key)` (lines 590 to 630) is
  `select_key(Some(key_path), key)` (lines 484 to 526): both find the
  stop by key path, select the member or row with that key and reveal
  it. One caller each (`view.rs` lines 1187 and 1386).

## Why it is worth less than it costs

The case served by `TabStop` is "the renderer's shape" with links
expanded. The keyboard is the only consumer that needs more than a path,
and it needs the data `TabStop` drops. The cost: a second enum and its
matches in five launcher files (`view.rs`, `confirm.rs`,
`view_keyboard.rs`, `view_panel.rs`), two maps rebuilt per tree, string
allocation per stop per frame, two extra tree walks, and two copies of
the overlay rule that a test has to keep in step.

## Proposal

- Give the kit's `Stop` owned data (paths as `SharedString` or `String`
  are already owned; keys become `String`, a collection's rows become
  their keys) and the key path it computed, and let `Keyboard` hold the
  kit's `Stops` result directly. Expand markdown links at the one place
  that needs them (the Tab order and `FocusedStop::Link`), or let the
  kit's `Markdown` stop carry the link count once the renderer counted
  it.
- Drop `keys`, `collections`, `stops::key_path_of`, `tab_stops_of`'s
  copying, and `restore` (callers use `select_key(Some(..))`).
- Read `scroll_from_field` and "shows an overlay" from the one walk the
  keyboard made, and hand the overlay flag to `TreeElement` (the owner
  knows it from `Keyboard::overlay_shows`) instead of re-deriving it per
  frame. Trees drawn without a keyboard (stats, rows, placeholders) hold
  no overlay by the host's display-only rules.

What is lost: the renderer's per-frame independence from the owner for
the overlay flag; a tree drawn without its owner's keyboard would need
to pass `false`. The kit's `Stop` gets a lifetime-free shape, which
costs some clones at settle time, once per tree instead of per read.

## Effort and risk

Medium. `keyboard_tests.rs` (645 lines) and `stops_tests.rs` (584 lines)
test through `TabStop`; most assertions survive a type change. No pixels
change. Check the "shared cases" test of `shows_overlay` goes with it.

## To assess

- Should `TreeElement` keep deriving the overlay flag itself (one cheap
  walk) for owners without a keyboard, or take it from the owner?
- Is the kit's borrowed `Stop<'t, A>` (pointing into the tree) worth
  keeping for the host's check, with an owned summary for the keyboard?

Found by Opus in the review of 2026-11-29 (rendering).

## Also found by Fable

I agree with the finding and add why the per-frame part matters more than it looks, and what else is rebuilt beside the keyboard's maps.

A view's tree is drawn as elements inside `Launcher::render`, not as a view of its own, so GPUI's `Window::request_animation_frame` notifies the launcher entity (`gpui/src/window.rs:2742`, `let entity = self.current_view(); self.on_next_frame(move |_, cx| cx.notify(entity))`). Every `animate` in the tree (a pulsing placeholder for rows not sent yet, a picture on its way, a spinner, the sliding progress) and the launcher's own busy bar therefore run the whole of `Launcher::render` about 60 times a second while they show. Updating a keyed state from a prepaint hook does the same once (`use_keyed_state` observes the state for the current view), which `collection.rs` does for `laid-out`, `widest`, `rest` and `followed`.

What one such frame rebuilds for a view, beside what Opus lists:

- `Launcher::view_owner` (`windows/launcher/view_panel.rs:222-268`): `selected_members()`, `selected_rows()` and `reveals()`, each a new map with a `key_path_of` string per stop; `view_owner::image_requests` clones every `ImageFrame` of the report with its `ImageSource` string; `FramePictures::new` collects them into a `HashMap`; `ContentImages::shown` builds a new `HashMap<ImageRequest, ShownImage>` in a new `Arc` (`content_images.rs:205-215`); `icon_pictures` clones the tree's whole `HashMap<Icon, EntryIcon>` (`entries: entries.clone()`, `view_panel.rs:296`).
- `Launcher::key_context` calls `open.selected_actions(..)`, which builds a `Vec<Action>` with cloned labels (`view.rs:307`, `port_actions`), and `open.active_option(..)` formats a key string and calls `selected_rows()` again (`view.rs:359`).
- The renderer formats a path string and a key path string per node (`Context::child`, `primitive/mod.rs:393-401`) and a group name per actionable (`actionable.rs:43`), and clones the `Context` (five `SharedString`s and four handles) per node. At the cap of 2 000 nodes that is several thousand allocations a frame.

None of this is wrong, and GPUI is built to rebuild elements each frame. But the data that changes per frame is small (the hover, an animation's phase), and the data rebuilt is everything. Two cheap steps before any restructuring:

- Keep the owner's selection maps and icon table in `OpenedView`, rebuilt when the keyboard or the tree changes (`settle`, a move, a select), and hand the frame an `Rc` of them. `ViewOwner` then costs a few reference counts.
- Let `Keyboard` store each stop's key path once at `settle`, as Opus proposes.

Whether the path strings per node are worth replacing (an interned id per node, computed once per tree and stored beside it) should be decided by a measurement of a 2 000 node view with a spinner in it, not by reasoning. The lead log has no such number; the visual tests draw single frames.

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: medium. Both reviewers agree.
- Holds (line ranges drifted). Take Fable's two cheap steps with it: keep the owner's selection maps and icon table in `OpenedView`, rebuilt on settle or a move, and store each stop's key path once at settle.
- Do with or before the smaller step of 01M8MJVE7T (both touch `Keyboard`), and measure before deciding on per-node path strings.

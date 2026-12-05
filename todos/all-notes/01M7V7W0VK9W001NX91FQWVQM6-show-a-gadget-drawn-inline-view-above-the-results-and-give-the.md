---
title: "Show a gadget-drawn inline view above the results and give the calculator its answer back"
kind: feature
component: gadget-host
status: blocked
origin: discussion
tags: [gpui-rewrite, api-design, security, accessibility, capabilities, testing]
---
# Show a gadget-drawn inline view above the results and give the calculator its answer back

Step U3 of the gadget UI and API plan. A gadget's search response may carry, besides its rows, one inline view: a block of display nodes in a frame of its own above the result list, with actions through the six slots, the first keyboard stop, ranked by a score. Only a gadget with the `inline-view` permission, shown in the install review, may send one. This is the first gadget-drawn UI, so it is also the step that adds the open tree (the model crate's tree, builders and validator, the vocabulary file and the host's conversion of a tree) that every later view reuses. It gives the calculator its answer back without a prefix: `2+2` typed anywhere shows `4` above the list (the answer stays invisible until this step, as today's `InlineUi` is, architecture 14.2 U1 "Interim"). Architecture: `plans/gadget-ui2/architecture.md in the GPUI rewrite logbook`, sections 3.2, 4, 5, 9.2, 9.3, 9.9, 9.12, 11.2, 11.10, 12.1, 13 and 14.2 (U3). Step R5, results in the open tree, lands together with this step and is its own todo.

## Scope

Model crate `gadgets/gadget-ui/` (created minimal in U1: `Cmd`, `Effect`, `Key`, `Prop` and `Value`, `ViewRequest`, `Scored`, `SearchResponse`, a minimal `ui::Item` with private fields built only through the final builder API). U3 extends it, it does not create it:

- The tree: node, props, builders of architecture 11.10 for the kinds the inline needs (`stack`, `divider`, `spacer`, and the display leaves `text`, `icon`, `badge`, `facts`, `progress`, `time`) and the item and inline builders, `Node<M>` generic over the gadget's message with `ui::Content = Node<Never>` (no actions at compile time), one `Actions`, `Icon`, `Action<M>` with `impl<M> From<M> for Action<M>` (compatibility with the SDK's other `From` impls is unverified, architecture 17.2).
- The validator with `Caps::HOST` (`Caps` has private fields, only `validate` builds a `ValidTree`), cleaning (architecture 9.3), the link rule, vocabulary decode, `ui::validate`, `ui::validate_inline`, `ui::dump`, `ui::fit` (5.5). Caps (9.2): 2 000 nodes, depth 24, 256 children per layout container, key 1 to 128 bytes, action payload 4 KiB, tree text 2 MiB, one-line text 256 graphemes, block text 128 000 characters. Structural rules refuse the tree, data rules repair it. An inline's content is any display leaf of architecture 4.2 plus `stack`, `divider` and `spacer`: no collection, detail or form. `image`, `markdown` and `code` arrive with U5, and before that the validator refuses an inline that uses them (F15 below applies). An action inside its content is refused by the validator as it is by the type.
- The vocabulary file with its first entries (kinds, properties, class `decorative` or `must-understand`, `since` level, fallback) and the conformance test: a tree from every builder decodes on the host with zero diagnostics (5.4). Everything is level 1.
- `ui::inline(key, title, ui::Content)` with slot methods, `ScoredInline`, `.scored(score)`, `ui::content::value(value, caption)` (84 points, Q4) and `ui::content::error(message, caption)`.

WIT (`torchsnap:gadget` next minor, lockstep, architecture 13): U3 adds the node types to the existing `tree` interface, which U1 shipped with only `prop` and `value` (review change S1), so the change is additive. At U1 `ui-types` uses only `tree.{prop}`; U3 adds the uses of `tree` and `image-bytes`:

```wit
record node { kind: string, key: option<string>, props: list<prop>, children: list<u32> }
record tree { root: u32, nodes: list<node>, props: list<prop> }
record image-bytes { key: string, bytes: list<u8> }
// search interface
record search-response {
  results: option<tree>,   // R5: root ts.results, one ts.item child per row, each with its score
  inline: option<tree>,    // root ts.inline; needs the inline-view permission
  props: list<prop>,
}
```

`search-response` as a record of a results tree and an inline tree is part of this step; what the host does with `results` is R5.

Core (`crates/torchsnap-core/src/`):

- The conversion of a tree with the wire rules of 5.3 (root index 0, every index referenced at most once, every reference to a higher index than its referrer), the icon gate (9.7: gated icon paths), and `validate(tree, Caps::HOST)` right after the guest call on core's blocking pool (9.2). The exact home is `wasm/bindings.rs` and `wasm/bridge.rs` (`WasmGadgetBridge`, the `ErasedSearch` impl, `search`).
- Refresh dwell for the inline (R3 builds the refresh and the dwell rule for rows): an Enter or slot key within 400 ms of a refresh that changed the shown inline's owner gadget, key, title, content or any slot message is dropped with the footer text "Changed, press again".
- Inline choice: at most one inline per result list; the highest score wins, scores 0 to 1 000 (larger counts as 1 000; documented as 1 000 = the query can only mean this, 500 = a likely reading). Ties go to gadgets listed in `gadgets/bundled.toml` first, then by gadget id (the id order is the one `cmp_sort_key` uses for rows, `commands/types.rs`). The rule "the inline slot goes to the first gadget to finish" in `gadget_host.rs` (around `GadgetResponse::InlineUI`) goes away. An inline from a gadget without the permission is dropped with a warn record. A tree the host cannot draw or refuses (unresolved, invalid, or using a node kind not yet allowed) is not shown, writes a `gadget.ui` record and shows the footer message line with the gadget's name, rate-limited like `show-message` (at most one change per 2 s per gadget, shown for 4 s or until the next user input; architecture 9.4); the response's rows still show.
- The entry store resolves the inline's six slots as it does a row's (`entry_store.rs`); the gadget receives the slot's message like a row's (`execute` until R1's `Gadget::update` maps it).
- Between U3 and R6, actions in result trees (rows and the inline) go to `gadget-events.action`. `search.execute` stays in the WIT but is unreachable until R6 removes it.
- The validator's link rule (scheme `http` or `https`, authority parsed, userinfo refused, host non-empty and ASCII with IDN only as punycode, no backslash, at most 2048 bytes, architecture 9.3) and the display-name check of 9.4 (cleaned and unchanged, non-empty, one line, at most 40 graphemes, refused when the confusable skeleton matches "Torchsnap" or a bundled or installed gadget's name, at install, debug load, update and every load; today `gadget.name` has no check, `crates/torchsnap-core/src/wasm/manifest/mod.rs`) come with the validator in this step. Both are parts of the todo listed under Relations.
- From U1 on, the calculator evaluates a math query without prefix and discards the result, so its heuristic setting stays in use (a TODO comment in `gadgets/calculator/` cites this todo). This step turns that result into the inline and removes the comment.
- The `inline-view` manifest permission (`[permissions] inline-view = true`, `wasm/manifest/permissions/`) and its line in the install review (`gadget_install/`).

UI (`crates/torchsnap-ui`, `crates/torchsnap-app/src/windows/launcher/`):

- `TimeLabel` (the `time` node is inline content, relative times kept current once a minute, Q14), `display` text style (28/36 proposed), `Tone::Warning`, `Tone::Success`, `Colors::success` (today `Tone` is `Neutral`, `Accent`, `Error`, `crates/torchsnap-ui/src/controls/badge.rs`).
- The inline in the launcher (3.2): frame of the host's own, height from content between 56 and 140 points clipped beyond, the result list takes the rest of the 448-point room in whole rows and at least one. Keyboard: on each new query the selection starts on the inline, Enter runs its primary action, Down moves to the first row, Up from the first row moves back, the slot keys act on it, the footer shows its slot labels. Title required: the inline's accessible name and what the footer and VoiceOver name when it is selected (ADR 0085). A `crates/torchsnap-app/tests/architecture.rs` `CRATE_RULES` row for the model crate and the source-text paths there, and ADR 0073's crate table.

SDK (`gadgets/gadget-sdk/src/`): the `testing` harness (base from R1: wrapper modules with native fakes, `testing::start`, `search`, `update`, `stats`) gains `validate`, `dump` and the inline assertions (`session.tree().inline()`-style checks on a search response's inline; architecture 9.12, 11.9).

Gadgets: the calculator returns its answer without a prefix as an inline (12.1, `gadgets/calculator/src/lib.rs`, `CalculatorPlugin::search`) with `inline-view = true` in its manifest.

## Breaks

`torchsnap:gadget`'s next minor, lockstep; a gadget built against the previous minor stops loading. "Breaks" here means builds from outside the repository stop loading; none exist before U7 (Q31). The bundled gadgets, the workspace's other gadgets and the fixtures under `crates/torchsnap-core/tests/fixtures/` are rebuilt in lockstep in this step, which Q31 accepted for every 0.x minor.

## Decisions

- 2026-11-20, maintainer: an inline view instead of a card row: one block above the list, display nodes, actions through the slots, first stop, gated by a permission (3.2).
- 2026-11-20, maintainer: the inline value height is 84 points (Q4).
- 2026-11-20, maintainer: tones only, no own colours (Q20).
- 2026-11-20, maintainer: no gadget chip and no marker for gadgets outside the bundle (Q21, Q41); launcher only (Q22).
- 2026-11-20, maintainer: a view the host cannot draw is refused, never shown in part (Q32).
- 2026-11-20, lead: the inline with the highest score wins, only with the permission (L2); ties go to bundled gadgets first, then by gadget id (review change F13).
- 2026-11-20, lead: both packages stay at 0.x until U7 (L3), so this break is a minor.
- 2026-11-20, lead: the link host rule and the display-name check move from U7 into this step, with the validator.

## Open questions

None to decide. Unverified and to check during the work (architecture 17): that a tree near the 2 MiB text cap does not stall GPUI text layout on the main thread; the cap values against the bundled gadgets (first values); the model crate as a path dependency across the two workspaces (a U0 item); `impl<M> From<M> for Action<M>` against the SDK's other `From` impls; that an entry store holding inline views does not make `EntryStore::get`'s clone costly.

## Done when

- Typing `2+2` with no prefix shows `4` in an inline frame above the result list with the calculator's slots in the footer; Enter copies; Down and Up move between inline and rows; with no inline the list is unchanged. A gadget without `inline-view` that sends one is dropped with a warn record and the install review shows the permission line for the calculator.
- Tests, core: one per structural rule and per cap with its outcome; wire rules (index 0, shared child, backward reference); cleaning; names, links, paths; the inline (highest score wins, ties by gadget id, no permission is dropped, an unresolved or invalid inline is not shown and the footer message line names the gadget, rate-limited like `show-message`, rows of that response still show; an inline using `image`, `markdown` or `code` is refused before U5); the validator refuses an action inside inline content. Tests, model crate: conformance test over every builder, `ui::dump` snapshots, `ui::fit`. Tests, SDK: `validate`, `dump` and the inline assertions of the harness.
- Test: a tie between a bundled and a non-bundled gadget's inline goes to the bundled one; ties among equals go by gadget id.
- Test: a refresh replaces the shown inline with another gadget's, and an Enter or slot key within 400 ms is dropped with "Changed, press again"; the same keys after 400 ms run.
- App: role and label of the inline with the ADR 0085 helpers, the key routing of the inline (Enter, Down, Up, slot keys), the footer labels, the 56 to 140 point height rule, screenshot of the calculator inline.
- Docs: the `inline-view` permission and the install review line, in ../torchsnap-docs on the `next` branch. CHANGELOG `Added`: the calculator shows its answer above the results again. `just fullcycle` is green.

## Relations

- Part of: [Rebuild the gadget API and gadget UI on one declarative model](01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md)
- Depends on: [Bound guest fuel, memory, time and file reads before gadgets draw UI](01M7V7QX7243H0YRG54TK7RH9Z-bound-guest-fuel-memory-time-and-file-reads-before-gadgets-draw-ui.md)
- Depends on: [Move gadget state into one value with a single Gadget trait](01M7V7QT1TFQRDAY6DMGVH9TNZ-move-gadget-state-into-one-value-with-a-single-gadget-trait.md), in the recommended order; under "UI first" (architecture 14.1) U3 runs on the interim shape and needs nothing from R1
- Relates to: ADR 0114, the decision this step starts to carry out
- Relates to: [Check gadget display names, link hosts and parent segments in asset paths](01M7TY9C88NCKG34QE7NA8QSA5-check-gadget-display-names-link-hosts-and-parent-segments-in-asset-paths.md), this step takes its link host rule and display-name check with the validator (the `..` path rule of that todo is not part of this step unless the image paths arrive here); closing or rewriting that todo is the lead's call
- Relates to: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md), the inline's accessible name

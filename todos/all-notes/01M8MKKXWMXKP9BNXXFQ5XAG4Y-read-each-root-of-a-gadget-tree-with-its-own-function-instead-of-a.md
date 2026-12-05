---
title: "Read each root of a gadget tree with its own function instead of a trait that takes the root and can refuse it"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, api-design]
---
# Read each root of a gadget tree with its own function instead of a trait that takes the root and can refuse it

The host reads a gadget's tree through `FromWire::from_wire(tree, root, caps)`, a trait implemented for `Primitive<String>` and for `InlineTree<String>`. The `root` argument says which of the four roots (view, inline, stats, and since the settings `view` item the settings view) the tree is. Four of the eight combinations of type and root make no sense, so each implementation starts by refusing them with `RefusalKind::WrongRoot`, an error only the host's own code can cause. Four functions, one per root, each returning its type, cannot be called wrongly.

## Finding

`gadgets/gadget-ui-host/src/primitive_check.rs`:

- `enum Root { View, Inline, Stats, SettingsView }` and `Root::name` (from line 60), `trait FromWire` (line 87).
- `impl FromWire for Primitive<String>` (line 92): `Root::Inline` returns `WrongRoot` ("an inline view reads as an inline tree, with its key and title").
- `impl FromWire for InlineTree<String>` (line 112): any root but `Inline` returns `WrongRoot` ("an inline tree is the root of an inline view only").
- `RefusalKind::WrongRoot` (`report.rs:101`), one test for it in `primitive_check_tests.rs`.
- All callers pass a constant root that matches the type: `crates/torchsnap-gadget-runtime/src/ui_tree.rs:186, 290`, `crates/torchsnap-gadget-host/src/lib.rs:2643`, `crates/torchsnap-gadget-runtime/src/test_trees.rs:113`, `gadgets/gadget-sdk/src/testing/session.rs:521`, `answer.rs:71, 113` (2026-12-05). Every caller also passes `&Caps::HOST`, the only value `Caps` has (its doc: "the only value is `Caps::HOST`").

## Why it is worth less than it costs

The trait gives a call that reads well (`Primitive::from_wire(..)`) and makes a wrong call possible; the refusal kind, its two messages and its test exist to catch a mistake of the host's own programmer at run time, in a function whose errors are otherwise all the gadget's. `Root` then only carries the display-only flag and a name for messages.

## Proposal

`pub fn read_view(tree: &TreeJson) -> Result<Primitive<String>, Refusal>`, `read_stats(..)` (display only), `read_settings_view(..)` and `read_inline(..) -> Result<InlineTree<String>, Refusal>`, each naming its root in refusals. `FromWire`, `Root` as a public type and `WrongRoot` go. Drop the `caps` parameter from the public functions while there, as only `Caps::HOST` exists; tests that need other caps use a crate-private variant.

What it loses: nothing at run time. Seven call sites change.

## Effort and risk

Small. Compiler-driven. Update `gadgets/gadget-ui-host/README.md` (lines 21, 58) and the "Wire format" paragraph of `docs/spec/gadget-ui.md`, at line 820, which shows `from_wire(&tree, root, &caps)`.

## To assess

- Keep `caps` as a parameter for the tests' sake, or hide it?

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small, compiler-driven.
- More callers than seven: test code and test support also call it (`decode_alloc.rs`, the emoji-picker and calculator tests through the SDK re-export, the clipboard tests, `bundled_gadget_wasm.rs`). Keep `caps` crate-private for the tests that build custom caps.

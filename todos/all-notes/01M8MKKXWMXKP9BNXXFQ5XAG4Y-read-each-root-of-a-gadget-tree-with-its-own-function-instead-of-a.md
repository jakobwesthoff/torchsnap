---
title: "Read each root of a gadget tree with its own function instead of a trait that takes the root and can refuse it"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, api-design]
---
# Read each root of a gadget tree with its own function instead of a trait that takes the root and can refuse it

The host reads a gadget's tree through `FromWire::from_wire(tree, root, caps)`, a trait implemented for `Primitive<String>` and for `InlineTree<String>`. The `root` argument says which of the three roots (view, inline, stats) the tree is. Two of the six combinations of type and root make no sense, so each implementation starts by refusing them with `RefusalKind::WrongRoot`, an error only the host's own code can cause. Three functions, one per root, each returning its type, cannot be called wrongly.

## Finding

`gadgets/gadget-ui-host/src/primitive_check.rs`:

- `enum Root { View, Inline, Stats }` and `Root::name` (lines 57 to 77), `trait FromWire` (83 to 86).
- `impl FromWire for Primitive<String>` (88 to 106): `Root::Inline` returns `WrongRoot` ("an inline view reads as an inline tree, with its key and title").
- `impl FromWire for InlineTree<String>` (108 to 160): any root but `Inline` returns `WrongRoot` ("an inline tree is the root of an inline view only").
- `RefusalKind::WrongRoot` (`report.rs:104`), one test for it in `primitive_check_tests.rs`.
- All callers pass a constant root that matches the type: `crates/torchsnap-gadget-runtime/src/ui_tree.rs:249, 351`, `crates/torchsnap-gadget-host/src/lib.rs:2619`, `crates/torchsnap-gadget-runtime/src/test_trees.rs:103`, `gadgets/gadget-sdk/src/testing/session.rs:515`, `answer.rs:87, 128`. Every caller also passes `&Caps::HOST`, the only value `Caps` has (its doc: "the only value is `Caps::HOST`").

## Why it is worth less than it costs

The trait gives a call that reads well (`Primitive::from_wire(..)`) and makes a wrong call possible; the refusal kind, its two messages and its test exist to catch a mistake of the host's own programmer at run time, in a function whose errors are otherwise all the gadget's. `Root` then only carries the display-only flag and a name for messages.

## Proposal

`pub fn read_view(tree: &TreeJson) -> Result<Primitive<String>, Refusal>`, `read_stats(..)` (display only) and `read_inline(..) -> Result<InlineTree<String>, Refusal>`, each naming its root in refusals. `FromWire`, `Root` as a public type and `WrongRoot` go. Drop the `caps` parameter from the public functions while there, as only `Caps::HOST` exists; tests that need other caps use a crate-private variant.

What it loses: nothing at run time. Seven call sites change.

## Effort and risk

Small. Compiler-driven. Update `gadgets/gadget-ui-host/README.md` (lines 21, 57) and the "Wire format" paragraph of `docs/spec/gadget-ui.md`, which shows `from_wire(&tree, root, &caps)`.

## To assess

- Keep `caps` as a parameter for the tests' sake, or hide it?

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small, compiler-driven.
- More callers than seven: test code and test support also call it (`decode_alloc.rs`, the emoji-picker and calculator tests through the SDK re-export, the clipboard tests, `bundled_gadget_wasm.rs`). Keep `caps` crate-private for the tests that build custom caps.

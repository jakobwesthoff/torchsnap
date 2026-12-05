---
title: "Drop the node type parameter of the primitive props and the kind names only tests read"
kind: refactor
component: gadget-sdk
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, api-design]
---
# Drop the node type parameter of the primitive props and the kind names only tests read

The props types of `gadgets/ui-kit` that hold other nodes are generic over
a node type `N` (`DivProps<N>`, `ActionableProps<A, N>` and five more).
Since the second `Ui` backend went, `N` is `Primitive<A>` at every use, and
the seven `map_nodes` functions that turned one node type into another
have no caller left, not even a test. The same file family carries three
spellings of a primitive's name, two of which only tests read. This todo
proposes to remove the parameter, the dead functions and the two spare
names.

## Finding

`gadgets/ui-kit/src/primitives.rs`:

- `DivProps<N>` (line 54), `VirtualListProps<N>` (528), `VirtualGridProps<N>`
  (639), `ActionableProps<A, N>` (788), `TabgroupProps<N>` (843),
  `OverlayProps<A, N>` (887), `AnimateProps<N>` (925) take the node type as
  a parameter. The module doc (lines 8 to 12) gives the reason: "The wire
  tree holds wire nodes there, the GPUI backend elements ... `map_nodes`
  turns one into the other."
- That second backend no longer exists. Commit `df0b9f308` ("Draw one tree
  of primitives with a renderer instead of two Ui backends") removed it.
  Every use in the workspace names `Primitive<A>` or the alias `Tree` for
  `N`: the list in `gadgets/ui-kit/src/primitive.rs` lines 30 to 41, the
  renderer's `render` functions (`crates/torchsnap-ui/src/primitive/div.rs`
  line 23 and its siblings), `stops.rs`, the components and the gadgets'
  tests. `rg 'Props<' gadgets crates` finds no other instantiation.
- `map_nodes` is defined seven times (lines 92, 585, 683, 807, 861, 900,
  931, about 85 lines) and `rg map_nodes` finds no caller in the
  repository, tests included.
- The parameter costs more than the dead functions. Lines 46 to 49 explain
  that a plain `#[serde(default)]` on a field holding `N` or `A` would ask
  for `N: Default`, so the fields name default functions (`Vec::new`,
  `Actions::new`, `no_command`, `RowSource::default`), `DivProps` has a
  hand-written `Default` (lines 75 to 89), and each `PrimitiveProps` impl
  repeats `N: Serialize + DeserializeOwned + Clone`. `primitive.rs` needs
  the `Leaf`/`Boxed` type aliases and a `bound(...)` on the enum partly for
  the same reason.

Three names per primitive, `gadgets/ui-kit/src/primitive.rs`:

- the serde name of the `Primitive` variant (`rename_all = "snake_case"`),
  which is what the wire uses;
- `PrimitiveKind` with `ALL` and `name()` (lines 61 to 77) and
  `Primitive::kind()` (79);
- `PrimitiveProps::KIND` on every props type, read through
  `Primitive::props_kind()` and `kind_of` (lines 101 to 106, 133 to 135).

`rg 'PrimitiveKind|props_kind|::KIND'` finds readers only in
`gadgets/ui-kit/src/wire_tests.rs` (lines 191, 231, 252) and
`walk_tests.rs` (39, 40), plus the re-exports in `ui-kit/src/lib.rs` line
31 and `gadget-ui/src/lib.rs` line 64. The test
`a_nodes_wire_name_is_its_kind_and_its_props_kind` exists to prove that
the three spellings agree. No product code asks a node for its kind or a
props type for its `KIND`. `docs/spec/gadget-ui.md` ("Wire format") shows
`const KIND` as part of the trait.

## Why it is worth less than it costs

The parameter served a design with two backends that was dropped. Today
it serves no case: nobody builds a `DivProps<SomethingElse>`. It costs
about 85 dead lines, the serde default workarounds, wider trait bounds on
every impl, and a module doc that describes an architecture the code no
longer has, which is what a newcomer reads first. The two spare kind
names cost an enum, a trait constant on twelve types, two accessors and a
test whose only job is to keep them equal to the one name that matters.

## Proposal

- Replace `N` by `Primitive<A>` in the seven props types
  (`DivProps<A>`, `ActionableProps<A>` and so on) and delete `map_nodes`.
  Check whether plain `#[serde(default)]` then works for `children`, and
  whether `DivProps` can derive `Default`; the `A`-typed fields (`actions`,
  `dismiss`) keep their named defaults.
- Delete `PrimitiveProps::KIND`, `props_kind` and `kind_of`. Keep
  `PrimitiveKind` only if a reader outside tests is wanted (an author
  matching on kinds); otherwise delete it and let the walk test match on
  the variants.
- Rewrite the module docs of `primitives.rs` and `primitive.rs`, and the
  trait shown in `docs/spec/gadget-ui.md`.

What breaks: the type names in the gadgets' tests and in the renderer's
signatures change (`DivProps<Tree>` becomes `DivProps<Cmd>` or gains an
alias). The wire stays byte for byte the same, as serde never saw `N`.
Nothing a gadget author writes through the components changes.

Alternative: keep `N` and delete only `map_nodes` and the spare names.
That removes the dead code but leaves the parameter without a purpose.

## Effort and risk

Small to medium. Mechanical, compiler-driven. Check: `wire_tests.rs`
round trips (the wire must not change), the gadgets' WASM builds, the
SDK docs in `../torchsnap-docs` if they name `PrimitiveKind` or `KIND`.
The recursion `Primitive<A>` inside `DivProps<A>` inside `Box` in
`Primitive<A>` needs the serde bound on the enum to stay.

## To assess

- Is a second node type planned again (for example the `input` primitive
  or a host-only element in a tree)? If yes, say where, and keep `N`.
- Should `PrimitiveKind` stay as public API for gadget authors, or go?
- Does removing `N` let `Leaf`/`Boxed` in `primitive_list!` collapse, or
  does the renderer's dispatch macro still need the shape?

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small to medium, compiler-driven. No wire change.
- Holds; `map_nodes` has no caller. More sites than listed: `gadgets/ui-kit/README.md:16` names `PrimitiveKind`, and gadget and built-in tests spell `DivProps<Tree>` (calculator, emoji-picker, clipboard view tests).
- Drop `PrimitiveKind` as well unless an author use is named; nobody reads it outside tests.

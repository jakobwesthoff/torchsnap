# torchsnap-ui-kit

The part of gadget UI that the host and the gadgets share and that knows
nothing of GPUI. It builds natively for the host and for `wasm32-wasip2`
for the gadgets, and depends on no other `torchsnap-*` crate, which the
architecture test checks.

It holds:

- the props of every layout primitive (`src/primitives.rs`), which are the
  wire types of a gadget's tree, each a `Primitive` with its wire name, its
  key and a `check` of the values its type cannot rule out;
- the tokens and sizes the props are made of (`src/tokens.rs`,
  `src/size.rs`);
- the list of primitives in `src/node.rs`, from which a macro makes the
  wire node `Node`, `PrimitiveKind` and `Node::build`;
- the `Ui` trait, one method per primitive, and its SDK backend `WireUi`,
  whose nodes are wire nodes;
- the actions of a row or an entry (`Action`, `Actions`, `Slot`), `Icon`
  and `Key`, which `torchsnap-gadget-ui` re-exports under the paths
  gadgets already use.

[The gadget UI specification](../../docs/spec/gadget-ui.md) describes
the layout, the look and the wire format, and the GPUI backend in
`torchsnap-ui` that implements `Ui` for the host.

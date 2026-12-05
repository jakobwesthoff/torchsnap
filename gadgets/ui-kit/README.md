# torchsnap-ui-kit

The part of gadget UI that the host and the gadgets share and that knows
nothing of GPUI. It builds natively for the host and for `wasm32-wasip2`
for the gadgets, and depends on no other `torchsnap-*` crate, which the
architecture test checks.

It holds:

- the props of every layout primitive (`src/primitives.rs`), which are the
  wire types of a gadget's tree, each a `PrimitiveProps` with its wire name, its
  key and a `check` of the values its type cannot rule out;
- the tokens and sizes the props are made of (`src/tokens.rs`,
  `src/size.rs`);
- the list of primitives in `src/primitive.rs`, from which a macro makes
  the tree type `Primitive`, `PrimitiveKind` and a `From` for each props
  type; the renderer in `torchsnap-ui` takes the same list through
  `primitive_list!` for its dispatch;
- the text types of the props, `Line` and `Block`, and the cleaning
  every string from a gadget passes (`src/text.rs`: `clean_text`,
  `clean_block_text`, `cut_graphemes`);
- the shared components in `src/components/`, functions that return a
  tree of primitives, with the heights a gadget lays out by;
- the actions of a row or an entry (`Action`, `Actions`, `Slot`), `Icon`
  and `Key`, which the model crate, the host and the SDK import from here;
- the stop walk (`src/stops.rs`), which decides a tree's tab stops, the
  members of its tabgroups and the placements the keyboard cannot serve.
  The host's check refuses what it refuses and the renderer's keyboard
  holds the stops it yields, each with its key path, its members' keys
  and its rows' keys; `src/stops_cases.json` holds the trees the tests of all
  three hold to the same verdicts.

[The gadget UI specification](../../docs/spec/gadget-ui.md) describes
the layout, the look and the wire format, and the renderer in
`torchsnap-ui` that draws a tree for the host.

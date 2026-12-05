# torchsnap-gadget-ui-host

The host's side of gadget UI: the decoder and the checks that read the
trees of an untrusted gadget, and the index the host builds its tables
from.

## How it works

A gadget builds the trees of its views, inline views and stats from the
primitives of `torchsnap-ui-kit`, and the rows of its search answers and
catalog with `torchsnap-gadget-ui`. The SDK writes each as JSON text, and
the host reads that text through this crate.

`decode.rs` refuses text over `Caps::json_bytes`, counts the objects and
list elements without keeping them, and decodes the types strictly: a
wrong type, a missing field, a value outside a closed set and an unknown
kind refuse the tree with the path and the reason. The primitives refuse
a field they do not know as well; the row types ignore one.

A tree of primitives is read with `from_wire`, from the trait `FromWire`:
`Root::View` and `Root::Stats` read a `Primitive<String>`, `Root::Inline`
an `InlineTree<String>`. The check repairs nothing. Any broken rule
refuses the tree with the node's path and the reason. Stats, an inline
view's content and the placeholder of a list or grid are display only.
`docs/spec/gadget-ui.md` lists the rules.

`index::index` walks a checked tree once, in tree order, and lists what
the host's tables need: the actionables with their actions, the overlay's
dismiss command, the markdown, the images and picture icons to load, and
the lists and grids with their key paths and excerpts. Every entry carries
the node's path on the kit's scheme (`torchsnap_ui_kit::path`), the name
the renderer gives the same node.

Rows stay data records. `validate_results`, `validate_results_with` and
`validate_catalog` check them against `Caps::HOST`, clean their text and
drop a row user data has broken; each repair is a `Diagnostic` in the
returned `Checked` value, and a structural fault is a `Refusal`.
`validate_results_with` takes a `Resolve` that maps each row's icon to
the host's own type. What passes comes out as `ValidResults` and
`ValidItem`, whose fields are private to this crate, so a value of those
types proves the check passed it. `corpus/` holds hand-written rows trees
that the host must decode.

No gadget depends on this crate: its `.wasm` would otherwise carry the
checks, and the architecture test fails on a gadget manifest that names
it. The one exception is the SDK, which takes it as an optional
dependency of its `testing` feature.

## Getting started

1. Read a view's tree the way the host does after a call, and index it.

   ```rust
   use torchsnap_gadget_ui_host::{Caps, FromWire, Root, index::index};
   use torchsnap_ui_kit::Primitive;

   let tree = Primitive::<String>::from_wire(&wire, Root::View, &Caps::HOST)?;
   for actionable in index(&tree).actionables {
       println!("{} runs {:?}", actionable.path, actionable.actions);
   }
   ```

2. Check the rows of a search answer.

   ```rust
   use torchsnap_gadget_ui_host::model::{Caps, validate_results};

   let checked = validate_results(&wire, &Caps::HOST)?;
   for diagnostic in &checked.diagnostics {
       println!("{}: {}", diagnostic.path, diagnostic.detail);
   }
   ```

## Where to look next

- `src/primitive_check.rs`: `FromWire`, `Root` and the rules of the trees
  of primitives.
- `src/index.rs`: the index of a checked tree.
- `src/rows.rs` and `src/valid_rows.rs`: the check of rows and catalogs,
  and the checked rows.
- `src/report.rs`: `Caps`, `Checked`, `Diagnostic` and `Refusal`.
- `src/decode.rs`: the byte cap, the pre-scan and the strict decode.

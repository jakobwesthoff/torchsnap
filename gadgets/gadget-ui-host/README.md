# torchsnap-gadget-ui-host

The host's side of gadget UI: the decoder and the validator that check the
tree of an untrusted gadget, and the checked tree they produce.

## How it works

A gadget builds its tree with `torchsnap-gadget-ui` and the SDK writes it as
JSON text. The host decodes that text through this crate. `decode.rs` refuses
text over `Caps::json_bytes`, counts the objects and list elements without
keeping them, and decodes the types of `torchsnap-gadget-ui` strictly: a wrong
type, a missing field, a value outside a closed set and an unknown kind refuse
the tree with the path and the reason (`RefusalKind::Decode`). A field the
types do not know is ignored.

`validate_view`, `validate_content`, `validate_inline`, `validate_results`,
`validate_catalog` and `validate_stats` then check the decoded tree against
the rules of `Caps::HOST`, clean its text and repair what user data can break.
Structural faults refuse the tree with a `Refusal`. Data faults are repaired,
and each repair is a `Diagnostic` in the returned `Checked` value. The
`validate_*_with` variants take a `Resolve` that maps the icons and highlights
the tree keeps to the host's own types.

What passes comes out as `ValidNode`, `ValidView`, `ValidItem` and the
other `Valid*` types. Their fields are private to this crate, so a value
of those types proves the validator passed it. `vocabulary.json` holds the
JSON Schema of each root and the placement rules of `src/placement.rs`. It is
generated from the types, and `contract_tests` fails when the file differs
(`UPDATE_CONTRACT=1` rewrites it). `corpus/` holds hand-written trees that the
host must decode; they are copied to `gadgets/released-api/trees/` with each
release.

No gadget depends on this crate: its `.wasm` would otherwise carry the
validator, and the architecture test fails on a gadget manifest that
names it. The one exception is the SDK, which takes it as an optional
dependency of its `testing` feature, so a gadget's tests validate as the
host does. The three traits `ValidateContent`, `ValidateInline` and
`ValidateView` add `validate`, `validate_with` and `validate_view_with` to
the model crate's nodes, and `torchsnap_gadget_sdk::testing` re-exports
them.

## Getting started

1. Validate an encoded view the way the host does after a call.

   ```rust
   use torchsnap_gadget_ui_host::model::{Caps, validate_view};

   let checked = validate_view(&wire, &Caps::HOST)?;
   for diagnostic in &checked.diagnostics {
       println!("{}: {}", diagnostic.path, diagnostic.detail);
   }
   let view = checked.value;
   ```

2. Validate a tree built in a test, with the traits.

   ```rust
   use torchsnap_gadget_ui_host::{ValidateContent as _, model};

   let checked = model::Content::from(ui::divider())
       .validate()
       .expect("a divider is valid");
   ```

3. Read the checked tree through its accessors, for example
   `view.collection()`, `view.header()` and `node.kind()`.

## Where to look next

- `src/validate.rs`: the validator and its rules.
- `src/valid.rs` and `src/valid_view.rs`: the checked nodes and the view
  laid out as the host draws it.
- `src/report.rs`: `Caps`, `Checked`, `Diagnostic` and `Refusal`.
- `src/check.rs`: the traits for a gadget's tests.
- `src/decode.rs`: the byte cap, the pre-scan and the strict decode.
- `src/placement.rs` and `vocabulary.json`: where each kind may stand, and the
  generated schema.

# torchsnap-gadget-ui-host

The host's side of gadget UI: the validator that checks the tree of an
untrusted gadget, the checked tree it produces, and the vocabulary of
kinds and properties the host knows.

## How it works

A gadget builds its tree with `torchsnap-gadget-ui` and the SDK writes it
into the flat wire table. The host reads that table through this crate.
`validate_view`, `validate_content`, `validate_inline` and
`validate_results` check every node against the rules of `Caps::HOST`,
clean its text and repair what user data can break. Structural faults
refuse the tree with a `Refusal`. Data faults are repaired, and each
repair is a `Diagnostic` in the returned `Checked` value.

The validator reads the properties of a node as the struct its kind declares
in `torchsnap-gadget-ui` (`model::declare`). `vocabulary` still filters the
properties first, so an unknown, wrong-typed or repeated property keeps its
diagnostic.

What passes comes out as `ValidNode`, `ValidView`, `ValidItem` and the
other `Valid*` types. Their fields are private to this crate, so a value
of those types proves the validator passed it. `vocabulary` lists the
kinds and properties with the level they need. `vocabulary.json` holds
the same table in a machine-readable form, and a test keeps the two
equal.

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
- `src/vocabulary.rs`, `vocabulary.json` and `vocabulary-levels.md`: the
  kinds, properties and levels.

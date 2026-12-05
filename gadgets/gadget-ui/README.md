# torchsnap-gadget-ui

The model of gadget UI: what a gadget asks the host to do, the rows a
search answers with and the cleaning every gadget string passes. It has no
WIT types.

## How it works

The host (`torchsnap-core`) and the gadget SDK both need to agree on these
values without a WIT boundary in between. The SDK encodes them into the
generated bindings, and core decodes the bindings back into them.

The crate holds what a gadget links: the node types, the builders and the
wire table. The validator, the checked tree and the vocabulary are in
`torchsnap-gadget-ui-host`, which no gadget depends on.

The properties of each node kind are declared once, as a serde struct in
`src/declare.rs`. The encoder writes a struct into the property list of a
wire node with `to_props`, and the host's validator reads it back with
`from_props` (`src/props.rs`). `src/wire_pin.golden` holds the table of one
tree per kind, so a change of the wire fails `wire_pin_tests`.

The main types are:

- `Cmd` and `Effect`: what a gadget asks the host to do after a call, such
  as dismiss the launcher, show a message, run a task or query again.
- `Item`, `Scored` and `QueryResponse`: the rows of a search and their
  scores.
- `View`, `Event` and the node tree: the gadget's own views.
- `clean_text`: strips control characters from every gadget string.

A gadget author rarely names this crate. The SDK re-exports what a gadget
needs through `torchsnap_gadget_sdk::prelude`.

## Getting started

1. Build a row with `ui::item`, give it an action in a slot, and score
   it. This is how the template gadget builds its entry.

   ```rust
   ui::item("template-echo", query)
       .subtitle("Typed after the tpl: prefix")
       .primary("Run demo", Command::Demo)
       .scored(1000)
   ```

2. Answer a call with a `Cmd` that says what happens next.

   ```rust
   Cmd::dismiss()
   Cmd::show_message(format!("open URL: {e}"))
   ```

3. Clean a string that came from outside before it reaches a row.

   ```rust
   let title = torchsnap_gadget_ui::ui::clean_text(&raw);
   ```

   The feature `send-tasks` makes the futures of `Cmd::task` and
   `Cmd::run` `Send`. Only the host's crates turn it on.

## Where to look next

- `src/cmd.rs`: `Cmd` and `Effect`.
- `src/item.rs` and `src/filter.rs`: rows and the matcher behind `rank`.
- `src/limits.rs`: the sizes the host allows a gadget's calls.
- `docs/api/gadget-development.md`: the gadget author's guide.

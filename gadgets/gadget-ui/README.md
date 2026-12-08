# torchsnap-gadget-ui

The model of gadget UI: what a gadget asks the host to do and the rows a
search answers with. It has no WIT types.

## How it works

The host (`torchsnap-core`) and the gadget SDK both need to agree on these
values without a WIT boundary in between. The SDK encodes them into the
generated bindings, and core decodes the bindings back into them.

The crate holds what a gadget links: `View` and its events, the excerpt
cut of a view's lists and grids (`excerpt`), the matcher that ranks rows
and filters lists (`filter`), and the encoders that write a tree, an
inline view or rows as the JSON text the host receives. A view's tree is
a `torchsnap_ui_kit::Primitive`; `ui` re-exports the kit's primitives and
components beside the rows. The host's check of a tree is in
`torchsnap-gadget-ui-host`, which a gadget links only through the SDK's
`testing` feature.

`encode_tree` maps the gadget's messages to command strings with the
kit's `try_map_commands` and writes the text with `serde_json`. The types
of `gadget-ui` and `ui-kit` use no `#[serde(flatten)]`, which an
architecture test checks.

The main types are:

- `Cmd` and `Effect`: what a gadget asks the host to do after a call, such
  as dismiss the launcher, show a message, run a task or query again.
- `Item`, `Scored` and `QueryResponse`: the rows of a search and their
  scores.
- `View`, `Event` and `ui::Primitive`: the gadget's own views.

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
   let title = torchsnap_ui_kit::text::clean_text(&raw);
   ```

   The feature `send-tasks` makes the futures of `Cmd::task` and
   `Cmd::run` `Send`. Only the host's crates turn it on.

## Where to look next

- `src/cmd.rs`: `Cmd` and `Effect`.
- `src/item.rs`: the rows of a search answer.
- `src/matcher.rs`: `ui::Matcher`, which ranks a gadget's items and
  computes the highlights of the texts its rows draw.
- `src/excerpt.rs`: how a view's long lists and grids are cut to their
  excerpts.
- `src/limits.rs`: the sizes the host allows a gadget's calls.
- `docs/api/gadget-development.md`: the gadget author's guide.

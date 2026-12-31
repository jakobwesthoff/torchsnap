# torchsnap-gadget-ui

This crate is a gadget's UI, as the gadget writes it. With it a gadget
answers a search with result rows or a small card above them, and it can
open views of its own: whole screens in the launcher, such as the
calculator, the calendar's month or the emoji picker's grid. It also holds what a gadget may ask
the host to do, such as closing the launcher or showing a message.
You'll end up here when you change what a gadget can show or ask for.

A gadget describes its UI as data, and the host draws it. The crate
builds for WASM inside every gadget, through the SDK, and natively in
the host, which reads the same types. It lives in `gadgets/`, the
workspace whose crates build for WASM, next to the SDK and the gadgets.

## How it fits together

A gadget shows up in the launcher in three ways. The first is rows: it
answers a search with rows that the launcher lists among the other
results. A gadget builds a row with `ui::item`, as the template gadget
does:

```rust
ui::item("template-echo", query)
    .subtitle("Typed after the tpl: prefix")
    .icon(Icon::Hero("puzzle-piece".into()))
    .primary("Run demo", Command::Demo)
    .scored(1000)
```

The second is an inline view: a small card that a search answer can
carry besides its rows, such as the calculator's result. The launcher
shows it above the results, and of all gadgets' cards only the one with
the best score. A card has no buttons or rows of its own. Its actions
belong to the card as a whole.

The third is views. A view is a screen of its own in the launcher,
laid out from the components of [torchsnap-ui-kit](../ui-kit/README.md):
lists, a list with a detail pane, grids, buttons, dialogs, text and
code. A view implements the `View` trait, which works like a small Elm
program:

- `open` builds the view's model when the view opens.
- `update` gets one event at a time and changes the model. An event is
  the text typed after the view's prefix, the row the selection moved
  to, a changed setting, or a message: an action the user ran, a timer
  that fired.
- `view` turns the model into a tree of components. The host draws the
  tree and keeps whatever needs keys and pixels to itself: the query
  field, the selection, scrolling and focus.
- `subscriptions` lists what the view keeps listening to: timers, the
  selection and its gadget's settings.

Whenever a gadget or a view handles an event, it answers with a `Cmd`.
A `Cmd` holds effects, which ask the host for something, such as closing
the launcher, showing a message, opening another view or running the
query again. It can also hold tasks: work that runs in the background
and hands its result to `update` as a message when it's done.

A WASM gadget gets all of this through the SDK, whose prelude re-exports
it, so a gadget rarely names this crate itself. The built-in gadgets
compiled into the app use it directly, and the host crates use it to
read what the gadgets send.

A WASM gadget's values reach the host in two forms. Effects cross the
WIT interface as generated types: the SDK converts them into the
bindings, and the runtime's `bindings.rs` turns them back into `Effect`.
Trees and rows cross as JSON text: the `encode_*` functions here write
it, and [torchsnap-gadget-ui-host](../gadget-ui-host/README.md) reads
and checks it on the host's side.

The `model` module exposes the rows and encoders as the host and the
SDK's test harness read them. Gadgets don't import it, and nothing in it
is promised to stay as it is.

## The clipboard

The module `clipboard` holds the clipboard rules that the host and the SDK
share. With them, both sides read a copy the same way, and a gadget's test
refuses the same writes as the app:

- `ClipFormat` names what a copy can hold, such as text or an image.
- `encode_paths` and `decode_paths` turn a list of copied files into bytes and
  back.
- `check` and `check_list` say whether content may go on the clipboard.
- `CopyQueue` keeps each copy until every gadget that needs it is done with it.
  [docs/gadget-host.md](../../docs/gadget-host.md#watching-the-clipboard)
  explains its rules.

## Making a change

To add an effect, add it to `Effect` and give `Cmd` a constructor for it in
`src/cmd.rs`. Name it in `Effect::honoured_in` there for the calls it works
in, as the host drops an effect the function does not name. A WASM gadget's
effects cross WIT, so the effect also needs a variant in the WIT world under
`gadgets/gadget-sdk/wit/`, its encoding in the SDK's `src/effects.rs` and its
decoding in the runtime's `src/bindings.rs`. A change to the WIT is a change of the gadget API, which
[the released-API check](../released-api/README.md) holds to a new
version.

To change what a row holds, start in `src/item.rs`. The fields of `Item`
are private and gadgets build a row with `ui::item`, so a row can grow
without a change in any gadget's source.

To change what a view can draw, go to `torchsnap-ui-kit`. The
components and the primitives they're made of live there, not here.
Their JSON is whatever serde writes for their types, so a new field
there also changes what crosses to the host.

This crate and the kit use no `#[serde(flatten)]`, and an architecture
test keeps it that way. A flattened field makes serde buffer every key it
doesn't know before it decodes, and the host's decoder could no longer
bound what a gadget's tree makes it allocate.

The feature `send-tasks` makes the futures of `Cmd::task` and `Cmd::run`
`Send`. A WASM gadget runs its tasks on one thread and needs no `Send`.
The host's crates turn the feature on, because a native view's task runs
on the host's runtime.

## Tests

The unit tests live next to the modules, in `src/*_tests.rs`.
`just test-gadget gadget-ui` runs them on your machine's target, without
`send-tasks`. `just test-gadgets` runs the whole gadgets workspace and
then this crate once more with `send-tasks`, as the host builds it. A
change to `Cmd`'s tasks is worth checking both ways.

`src/surface_tests.rs` keeps the encoders and the wire types out of `ui`
and in `model`, so a gadget that builds with `ui` can't come to depend on
them.

Every host crate that uses this crate is `torchsnap-storage` or depends
on it, so `just test-affected torchsnap-storage` runs their tests.

## Further reading

- The [Gadget UI](https://docs.torchsnap.app/development/gadget-ui/) pages of the docs site are
  the guide for gadget authors and show the crate from their side.
- [torchsnap-gadget-ui-host](../gadget-ui-host/README.md) reads and checks
  what this crate writes.
- `src/matcher.rs` explains how a gadget's scores sort among the host's
  catalog results.

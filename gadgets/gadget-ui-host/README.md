# torchsnap-gadget-ui-host

This crate is the host's side of gadget UI. A gadget sends its trees and
rows as JSON text, and this crate reads that text, checks it against the
host's limits and hands the host values it can trust. A WASM gadget is
untrusted, so the host checks every tree and row it sends before using
it. It lives in `gadgets/`, next to the SDK, whose `testing` feature
takes it. You'll end up here when you change a rule the host holds a
gadget's UI to.

## How it fits together

A gadget builds its UI with the types of
[torchsnap-gadget-ui](../gadget-ui/README.md) and
[torchsnap-ui-kit](../ui-kit/README.md), and writes them as JSON. On the
host's side, the WASM runtime reads a gadget's trees and rows through
this crate, and the gadget host checks every gadget's stats tree, native
or WASM, the same way.

There are two kinds of input. The first is a tree of primitives, read
with `from_wire`. The root says what the tree is, and each kind of tree
has rules of its own:

```rust
let tree = Primitive::<String>::from_wire(&wire, Root::View, &Caps::HOST)?;
```

- A view (`Root::View`) is a whole screen in the launcher. It may hold
  everything a tree can: buttons, tab groups, lists, grids, overlays,
  scrolling.
- An inline view (`Root::Inline`) is the small card above the search
  results. Its content only shows. It holds no buttons, tab groups or
  overlays, and nothing that scrolls, such as a long list or grid. Its
  actions belong to the card as a whole. It also carries a key, a title
  and a score of at most 1 000, which is why it reads as an `InlineTree`
  and not as a `Primitive`.
- A stats tree (`Root::Stats`) is what the stats item of the gadget's
  settings page shows. It only shows as well.
- A view on the settings page (`Root::SettingsView`) follows the rules
  of a view, without virtual lists or grids, scrolling or overlays.

The second kind of input is the rows of a search answer or a published
catalog. They stay plain records, and `validate_results`,
`validate_results_with` and `validate_catalog` in the `model` module
check them.

Reading goes from cheap to expensive. The decoder refuses text over a byte
cap, counts its objects and lists without keeping them, and only then
decodes it strictly with serde. A walk over the decoded tree then checks
what the types can't hold: counts, depth, the total text, keys, and where
a tab stop may stand. Nothing is repaired along the way. The first broken
rule refuses the whole tree or list of rows with a `Refusal` that names
the node's path and the reason, so the author fixes it where it comes
from.

What passes comes out in a form the host can trust. `index::index` walks
a checked tree once and lists what the host's tables need, such as the
actionables with their actions, the images to load and the lists and
grids whose excerpts the host asks for. Checked rows come out as
`ValidResults` and `ValidItem`, whose fields only this crate can set, so
holding one proves the check passed it. The limits work the same way, as
only this crate can make a `Caps`. `Caps::HOST` holds the limits of what
is drawn as a whole, such as a view. The rows of a search answer and a
published catalog get larger ones, `Caps::ANSWER` and `Caps::CATALOG`,
because the result list draws only the rows on screen.

No gadget depends on this crate. A gadget's code can't name a check or
a checked type, and its `.wasm` carries none of the checks. Whatever a
gadget sends, the host checks on its own side. The one exception is the
SDK, which takes the crate as an optional dependency of its `testing`
feature, so a gadget's tests check its trees as the host does.
An architecture test reads every manifest under `gadgets/` and holds them
to that.

## Making a change

A change here usually follows a change in the kit, or makes a check
stricter or looser.

A new component in `torchsnap-ui-kit` needs nothing here. A component
is built from primitives, so the host already reads and checks what it
writes.

A new primitive does. The walk in `src/primitive_check.rs` and the index
in `src/index.rs` match on every kind of primitive without a catch-all,
so the build fails until you add the new kind to both: how the walk
checks it, and what the host needs from it. The rules about the values
of one primitive, such as a length or a range, belong in that
primitive's `check` in the kit.

To make a check stricter or looser, find its rule. Most limits are the
fields of `Caps` in `src/report.rs`, where `Caps::ANSWER` and
`Caps::CATALOG` raise some values of `Caps::HOST`. A few of them come from
`torchsnap_gadget_ui::limits`, which the SDK shows to gadgets as well. A
rule about tab stops, such as what a tab group or a row may hold, is a
`Placement` in `gadgets/ui-kit/src/stops.rs`. The rules for trees that
only display something and for settings pages are part of the walk in
`src/primitive_check.rs`, and a new kind of refusal gets its variant of
`RefusalKind` in `src/report.rs`. The rules for rows are in
`src/rows.rs`, and the checked row is `ValidItem` in
`src/valid_rows.rs`.

A primitive refuses a field it doesn't know, while a row ignores one. That
way a host that drops a row field still reads the rows of a gadget that
sends it. A row's actions are strict again, since a misspelt slot would
drop an action.

## Tests

`just test-gadget gadget-ui-host` runs the crate's tests on your
machine's target. Most of them are unit tests next to the modules, in
`src/*_tests.rs`.

Two kinds of test go beyond that. `tests/decode_alloc.rs` measures how
much memory the decoder takes for hostile trees, with a counting
allocator. A text under the byte cap that made the host build millions
of objects would let one gadget exhaust the host. `corpus/` holds
hand-written rows, one answer with only the required fields and one with
every field, which the host must decode.

Every host crate that uses this crate is `torchsnap-gadget-services` or
depends on it, so `just test-affected torchsnap-gadget-services` runs
their tests.

## Further reading

- The module comments of `src/decode.rs` and `src/primitive_check.rs`
  list the rules.
- "Wire format" in
  [docs/spec/gadget-ui.md](../../docs/spec/gadget-ui.md#wire-format)
  describes the JSON of a tree and the rules it is read by.

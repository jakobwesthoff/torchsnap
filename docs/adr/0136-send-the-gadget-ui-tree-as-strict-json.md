# 136. Send the gadget UI tree as strict JSON

Date: 2026-11-25

## Status

Accepted

Amends [115. Evolve the gadget interfaces additively in two packages](0115-evolve-the-gadget-interfaces-additively-in-two-packages.md) (the tree is no table of node kinds and property lists)

Amended by [140. Build gadget UI from layout primitives shared by host and SDK](0140-build-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)

## Context

ADR 115 sends the gadget UI tree across WIT as a table of node kind names with
property lists. It does so because wasmtime compares WIT types by case and
field, so a typed tree cannot gain a kind without breaking the gadgets built
before it. What WIT no longer checks, code checks at run time.

Each node kind was described four times in code: the node and its builder, the
vocabulary table with `vocabulary.json`, the encoder and the validator. Two
test files kept the copies equal.

A gadget writes its tree, so the host reads it as untrusted input. The data
rules (lengths, counts, text cleaning, links) are needed in any transport and
repair a tree instead of refusing it (ADR 114).

## Decision

**The tree crosses WIT as JSON text.** In the WIT interface `tree`, `tree` is
`type tree = string`, and the record `node` is gone. `value` and `prop` stay,
since records that grow still end in `props: list<prop>` (ADR 115). The text
holds a view, an inline view, the rows of a search response, a published
catalog or a stats tree. Both packages stay at 0.11.0.

**One serde type per node kind.** The types live in `torchsnap-gadget-ui`
(ADR 135), which the SDK writes them with and the host reads them with. A node
is `{"key": "row-1", "kind": {"ts.badge": {"label": "new", "tone": "accent"}}}`.
Kind names keep their `ts.` prefix. Children nest. The builders wrap the node
structs of their kind. The host crate keeps the decoder, the validator and the
checked tree.

**Every kind and every root is an object.** `ts.divider` and `ts.spacer` are
`{}`. A root is an object: a view is a node, an inline view has `inline` and an
optional `score`, and the rows of a response or a catalog have `items`, which
is required. A field added to an object later cannot break a gadget built
before it. The types use no `#[serde(flatten)]`: serde buffers every key it
does not know when a field is flattened, which the decoder's counts below do
not bound. The architecture test fails on `flatten` in `gadgets/gadget-ui/src`.

**Decoding is strict.** `torchsnap-gadget-ui-host` decodes with `serde_json`
wrapped by `serde_path_to_error`. The host refuses the whole tree for malformed
JSON, text after the tree, a wrong type, a number outside the width its field
declares, a missing required field, a value outside a closed set and an unknown
kind. A field the types do not know is ignored, once or twice. The refusal has
the kind `Decode` and the detail `<root>.<path>: <reason>`, with the root named
`view`, `inline`, `results`, `catalog`, `stats` or `content`; the gadget's
console shows it. Each part is cut at 1 KiB before text cleaning, so cleaning
never runs over a long gadget text. The path is then cut to its last 256 bytes
behind an ellipsis and the reason to 256 bytes.

**Data rules stay repairs after decoding.** Lengths, counts, text cleaning,
keys, links, the fraction clamp, highlights past the text, sections, windows
and the calendar range of a time keep their code on the typed tree and report a
diagnostic. A value the declared type cannot hold is a `Decode` refusal. A value
the type holds and the data rules do not accept is repaired.

**The bounds on untrusted text.** In this order:

1. A text over `Caps::json_bytes`, 16 MiB, is refused as `TooLarge` before it
   is parsed. The data caps allow at most 2 MiB of text, JSON escaping makes it
   at most six times longer, and the largest lists and rows the caps allow add
   a few MiB of structure, so no tree within the data caps reaches the cap. A
   test adds these up from the caps and fails when a data cap grows past it.
2. A pre-scan reads the text without keeping anything and counts objects and
   array elements. It refuses past `10 * nodes + 3 * tree_list_elements`
   objects (`TooManyNodes`) and past `3 * nodes + 3 * tree_list_elements`
   elements (`TooManyListElements`). The factors are the most objects a counted
   node writes (a result row with every slot) and the most a list element
   writes (a fact with a time); tests measure both, and count every tree of the
   corpus against the bounds. A text the scan cannot read, such as a number
   past `f64`, a lone surrogate or nesting past 127 levels in a field the types
   do not know, is refused as `Decode` and never decoded.
3. The typed decode allocates what those counts allow. The test
   `gadgets/gadget-ui-host/tests/decode_alloc.rs` runs hostile texts of each
   root and list kind under a counting allocator and asserts the peak.
4. `serde_json`'s recursion limit stays on: 127 nested JSON levels decode and
   the 128th is refused. A container below a `scroll`, `split`, `detail` or
   `inline` costs three levels and one below a `stack` or a `group` four, so
   at most 42 or 31 such containers nest. `Caps::depth`, 24 node levels, stays
   the semantic limit. A test decodes the deepest accepted text in a debug
   build on a thread with a 1.5 MiB stack.
5. The count pass over the decoded tree keeps the node, key, text and list
   limits with their refusal kinds. Its refusals name the
   kind of the node and the limit, such as `ts.text: a list has 5000
   elements`, not the node's path. A tree over the node limit is refused with
   the path of the node that crosses it, counted as `wire_nodes()` counts. A
   node among the children the walk cuts from a container (past 256) has no
   path and is not named.

**One command mapping.** `map_commands` maps the commands of a tree of the
gadget's message type to the strings the wire carries. `encode_with` is
`map_commands` followed by `serde_json::to_vec`. A message that does not
encode fails the tree and names its slot.

**The version-skew layer is gone.** `requires-ui`, `fallback`, `required`,
class and `since` no longer exist, nor `HOST_LEVEL` and the refusals that went
with them. A gadget built for a newer host fails at load through the manifest's
`api` check (ADR 93, ADR 115). A gadget built for a major keeps running on a
later host of that major: a field added to a type has a serde default, a kind
or closed-set value is sent only by gadgets that use it, and a field a host
drops stays accepted and ignored. ADR 115's sentence that node kinds and
properties are names and property lists no longer holds. Kinds and fields are
the variants and fields of the serde types, and within a major they only grow.

**The vocabulary is generated from the types.**
`gadgets/gadget-ui-host/vocabulary.json`, format 2, holds the JSON Schema of
each root, made with `schemars` behind the feature `schema` of
`torchsnap-gadget-ui`, and the placement rules of `placement.rs`.
`contract_tests` writes it with `UPDATE_CONTRACT=1` and fails when the file
differs from the types. The tables `PropDef`, `KindDef`, `RecordDef` and
`ExtensionDef` and `vocabulary-levels.md` are gone. `placement_table_tests` puts each kind into
each entry point and checks the places and the number per tree that
`placement.rs` lists against the validator's answer.

**The released-copy check compares schemas.** In ADR 126 the rules V1 to V4 now
read:

- V1 a type of the release is gone, a field is gone, a field or a type has
  another schema, or the file has another format.
- V2 a closed set or the kinds of a tagged enum lost a value or a variant.
- V3 a field added to a type of the release is required, or a root is no
  object.
- V4 the placement of a kind tightened.

The copy of 0.10.0 has the old format, so the check reports `V1 format` once,
and the list of accepted breaks holds it. The trees of
`gadgets/released-api/trees/` (a minimal and a maximal tree per kind, one tree
per closed-set value, an inline view and rows) are hand-written JSON that the
live host has to decode, which `corpus_tests.rs` checks. A release copies the
trees with the rest of the contract, so the check protects the gadgets of the
release that ships them from then on.

**Icons and highlight units are resolved where the tree is checked.** The
host passes a `Resolve` to `validate_view_with`, `validate_inline_with`,
`validate_content_with` or `validate_results_with`. It runs once, after the
last refusal, over the icons and highlights the checked tree keeps, so a
refused tree and an icon the walk drops, such as a fourth accessory, cost it
nothing. `KeepIcons` leaves icons as written and `Icons::new` resolves them
with a closure. `map_icons` and `map_highlights` are not public.

**A fraction that is not finite is `null`.** `serde_json` writes `NaN` and
infinity as `null`, and the host reads a `null` fraction as an indeterminate
bar.

**What the types refuse or allow that the table did not.** Refused as `Decode`
where the table repaired or dropped:

- an unknown kind or a missing required field, which dropped the node (a root
  was refused);
- a value outside a closed set, which fell back to a default;
- a property of the wrong type;
- a negative or past-`u32` number in `max-lines`, a highlight offset, `total`,
  `offset`, the index fields, an item or inline `score` and a section's
  `first`;
- a grid layout without `size` or `aspect`, an image without `alt`, an inline
  view without `key` or `content`, an action slot with a label and no command,
  a group without `title`, a split with fewer than two panes, and a results or
  catalog root without `items`.

A collection without `total` is a whole list, as before, and an offset without
a total is refused. A badge accessory without `tone` and a time fact without
`style` take their defaults.

Still repaired: a `max-lines` of 0, highlight offsets past the text, an index
past the total, a `score` past 1000, a unix time outside the calendar range, a
blank `alt` and a key that cleans to nothing.

A fact counts as one list element, where the table counted three, and a
section as one, where it counted two. An `action.*` key on a leaf kind is an
unknown field and is ignored, where the table refused the tree.

## Consequences

Each node kind has one description, the serde type. The encoder, the decoder
and `vocabulary.json` come from it.

Every gadget of the workspace and every test fixture is rebuilt for the new
interface. On the `wasm32-wasip2` release build, `awake_gadget.wasm` went from
397 168 to 408 163 bytes and `calculator_gadget.wasm` from 2 267 383 to
2 340 295 bytes. Neither holds a function of a `Deserialize` implementation of
`torchsnap-gadget-ui`, of `serde_path_to_error`, of `schemars` or of
`torchsnap-gadget-ui-host`. `calculator_gadget.wasm` holds the matcher code of
`nucleo-matcher`, which its `filter` call uses. `awake_gadget.wasm` holds two
vector growth functions named after that crate and nothing else of it.

The new dependencies are `serde_path_to_error` 0.1.20 in both lockfiles and, in
the gadgets lockfile, `schemars` 1.2.3 with `schemars_derive`, `dyn-clone`,
`ref-cast`, `ref-cast-impl` and `serde_derive_internals`. `cargo metadata` lists
their licences as `MIT OR Apache-2.0` or `MIT`.

Tests that built a node table by hand build JSON. Tests that asserted a repair
listed above assert a `Decode` refusal with its path.

A tree written outside Rust has to match the schema in `vocabulary.json`, since
WIT no longer shows it.

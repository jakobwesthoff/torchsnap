# 50. Send the gadget UI tree as strict JSON between an author crate and a host crate

Date: 2026-11-25

## Status

Accepted

Amends [26. Version the gadget API in lockstep, declare it in the manifest and evolve the interfaces additively in two packages](0026-version-the-gadget-api-in-lockstep-declare-it-in-the-manifest-and-evolve-the-interfaces-additively-in-two-packages.md)

Amended by [35. Build gadget UI from layout primitives shared by host and SDK and show one inline view above the results](0035-build-gadget-ui-from-layout-primitives-shared-by-host-and-sdk-and-show-one-inline-view-above-the-results.md): the tree is made of layout primitives, and components in `torchsnap-ui-kit` build everything above them.

Amended by [105. Give catalogs and query answers row limits of their own](0105-give-catalogs-and-query-answers-row-limits-of-their-own.md): a catalog may hold 20,000 entries and a search answer 1,024 rows, each with caps of its own.

Amended by [111. Ignore a field of a row the host does not know](0111-ignore-a-field-of-a-row-the-host-does-not-know.md): an unknown field of a row is ignored, while primitives and actions still refuse one.

Amended by [122. Write the clipboard history as a WASM gadget that starts empty](0122-write-the-clipboard-history-as-a-wasm-gadget-that-starts-empty.md): the crate of the built-in gadgets is gone, so its tests no longer depend on `torchsnap-gadget-ui-host`.

## Context

ADR 26 sends the gadget UI tree across WIT as a table of node kind names with
property lists. It does so because wasmtime compares WIT types by case and
field, so a typed tree cannot gain a kind without breaking the gadgets built
before it. What WIT no longer checks, code checks at run time.

Each node kind was described four times in code: the node and its builder, the
vocabulary table, the encoder and the validator. Two
test files kept the copies equal.

A gadget writes its tree, so the host reads it as untrusted input. The data
rules (lengths, counts, text cleaning, links) are needed in any transport.

## Decision

**The tree crosses WIT as JSON text.** In the WIT interface `tree`, `tree` is
`type tree = string`, and the record `node` is gone. The text
holds a view, an inline view, the rows of a search response, a published
catalog or a stats tree.

**One serde type per primitive.** The types live in `torchsnap-gadget-ui`
(see "Two crates" below), which the SDK writes them with and the host
reads them with. A node
is an object with the primitive's name as its only key and its props as the
value, such as `{"text": {"text": "Hello", "size": "base"}}`. Children nest. The
host crate keeps the decoder, the validator and the checked tree.

**Every node and every root is an object.** A root is an object: a view is a node, an inline view has `inline` and an
optional `score`, and the rows of a response or a catalog have `items`, which
is required. A field added to an object later cannot break a gadget built
before it. The types use no `#[serde(flatten)]`: serde buffers every key it
does not know when a field is flattened, which the decoder's counts below do
not bound. The architecture test fails on `flatten` in `gadgets/gadget-ui/src`.

**Decoding is strict.** `torchsnap-gadget-ui-host` decodes with `serde_json`
wrapped by `serde_path_to_error`. The host refuses the whole tree for malformed
JSON, text after the tree, a wrong type, a number outside the width its field
declares, a missing required field, a value outside a closed set and an unknown
kind or an unknown field. The refusal has
the kind `Decode` and the detail `<root>.<path>: <reason>`, with the root named
`view`, `inline`, `results`, `catalog`, `stats` or `content`; the gadget's
console shows it. Each part is cut at 1 KiB before text cleaning, so cleaning
never runs over a long gadget text. The path is then cut to its last 256 bytes
behind an ellipsis and the reason to 256 bytes.

**Data rules refuse after decoding.** Lengths, counts, keys, links and
highlights past the text keep their code on the typed tree. A value the
declared type cannot hold is a `Decode` refusal, and so is a value the type
holds and a data rule does not accept. Nothing is repaired, in a tree of
layout primitives (ADR 35) or in the rows of a search response or a catalog:
a row that breaks a rule refuses the whole answer, with the row's path. The
texts of a row are `Line`s, so a text that is no line fails the decode with its
path. The builders of the SDK clean and cut the texts they are given, leave
out the highlight offsets outside their text and send the first 512 rows.

**The bounds on untrusted text.** In this order:

1. A text over `Caps::json_bytes`, 16 MiB, is refused as `TooLarge` before it
   is parsed. The data caps allow at most `tree_text_bytes`, 512 KiB, of text,
   JSON escaping makes it at most six times longer, and the largest nodes and
   list elements the caps allow add their structure, so no tree within the data
   caps reaches the cap. The test
   `the_byte_cap_is_above_what_the_data_caps_allow` adds these up from the
   caps and fails when a data cap grows past it.
2. A pre-scan reads the text without keeping anything and counts objects and
   array elements. It refuses past `49 * nodes + 3 * tree_list_elements`
   objects (`TooManyNodes`) and past `3 * nodes + 3 * tree_list_elements`
   elements (`TooManyListElements`). The 49 objects are what the fullest `div`
   writes: a grid, padding, every size and a look whose base and five states
   each set a step colour and the sides of the border. A list element writes at most
   one object per section, highlight offset or keyword, and the bound leaves
   room for three. A node and a list element each write one array element, its
   place in its list, and the bound leaves room for three of each. Tests
   (`the_fullest_div_fits_the_pre_scan_s_bound_per_node`,
   `the_objects_of_each_shape_stay_within_the_bound_per_unit`) measure these,
   and `corpus_tests.rs` counts every tree of the corpus against the bounds. A text the scan cannot read, such as a number
   past `f64`, a lone surrogate or nesting past 127 levels, is refused as `Decode` and never decoded.
3. The typed decode allocates what those counts allow. The test
   `gadgets/gadget-ui-host/tests/decode_alloc.rs` runs hostile texts of each
   root and list kind under a counting allocator and asserts the peak.
4. `serde_json`'s recursion limit stays on: 127 nested JSON levels decode and
   the 128th is refused.  `Caps::depth`, 24 node levels, stays
   the semantic limit. A test decodes the deepest accepted text in a debug
   build on a thread with a 1.5 MiB stack.
5. The count pass over the decoded tree keeps the node, key, text and list
   limits with their refusal kinds. Its refusals name the
   kind of the node and the limit, such as `text: a list has 5000
   elements`, not the node's path. A tree over the node limit is refused with
   the path of the node that crosses it, counted as `wire_nodes()` counts. A
   node among the children the walk cuts from a container (past 256) has no
   path and is not named.

**One command mapping.** `Primitive::try_map_commands` maps the commands of a
tree of the gadget's message type to the strings the wire carries.
`encode_tree` is `try_map_commands` followed by `serde_json::to_string`. A
message that does not encode fails the tree.

**The version-skew layer is gone.** `requires-ui`, `fallback`, `required`,
class and `since` no longer exist, nor `HOST_LEVEL` and the refusals that went
with them. A gadget built for a newer host fails at load through the manifest's
`api` check (ADR 26). A gadget built for a major keeps running on a
later host of that major: a field added to a type has a serde default, and
a primitive or closed-set value is sent only by gadgets that use it.
Primitives and fields are the types and fields of the serde types, and
within a major they only grow.

**The types are the vocabulary.** No table and no generated schema lists the
kinds and properties. Whether a kind needs a key is its type's: the key
field of a list, a grid, a tabgroup and an actionable is no `Option`, and
a `div`'s is. Where a kind may stand and how many a tree holds is the kit's
stop walk's (`torchsnap_ui_kit::stops`), and display-only content and the
caps, children per container among them, are the check's
(`primitive_check.rs` of `torchsnap-gadget-ui-host`). The kit's
`stops_cases.json` gives the trees the walk accepts and the ones it refuses;
the walk's tests, the host check's
(`every_shared_stop_case_is_accepted_or_refused_as_its_file_says`) and the
renderer's hold to its verdicts.

**The live corpus is the check.** `gadgets/gadget-ui-host/corpus/`
holds two hand-written search responses, `results-minimal.json` with only the
required fields and `results-maximal.json` with every field. `corpus_tests.rs`
asserts that these two files are the corpus, decodes each with the host's
decoder and checks the decoder's pre-scan bounds against them. Trees of
primitives are covered by the host check's tests
(`primitive_check_tests.rs`), the fullest `div` among them. The released-copy check of ADR 26 does not cover the
tree.

**The icons of rows are resolved where the rows are checked.** A tree of
layout primitives is checked by `FromWire::from_wire`, which takes the
tree, its `Root` and the `Caps` and no resolver. The rows of a search
response are checked by `validate_results` or, with a `Resolve`, by
`validate_results_with`. The resolver runs once, after the last refusal,
over the icons of the rows the check keeps, so refused or dropped rows
cost it nothing; their highlights stay the UTF-16 positions the host
scores with. `KeepIcons` leaves icons as written and `Icons::new`
resolves them with a closure.

**A fraction that is not finite is `null`.** `serde_json` writes `NaN` and
infinity as `null`, and the host reads a `null` fraction as an indeterminate
bar.

**What the types refuse or allow that the table did not.** Refused as `Decode`
where the table repaired or dropped:

- an unknown kind or a missing required field, which dropped the node (a root
  was refused);
- a value outside a closed set, which fell back to a default;
- a property of the wrong type;
- a negative number, or one past the width of its field, in `max_lines`
  (`u16`), a highlight offset, `total`, `offset`, a section's `first` and an
  item or inline `score` (`u32`);
- an action without a `command`, and a results or catalog root without `items`.

A collection without `total` is a whole list, and a nonzero `offset` without a
`total` is refused.

In the rows of a search response or a catalog, a text that is no line is a
`Decode` refusal, and the walk refuses the first row with a key that is
unusable (`MissingKey`) or used before (`DuplicateKey`), a blank title
(`BlankTitle`), an action over the payload cap (`ActionTooLarge`) or with a
blank or unfit label, or a highlight offset past its text (`BadValue`), and
a list of more than 512 rows (`ListTooLong`). In a tree of primitives a
`max_lines` of 0, highlight offsets past the text, a section's `first` past
the total, a blank `alt` text and an inline `score` above 1 000 are refused as
`BadValue`.

## Two crates

`torchsnap-gadget-ui` once held both sides of gadget UI: the node types and
the builders an author uses, and the validator that checks the tree of an
untrusted gadget, the validated tree and the placement rules. Every gadget
linked the whole crate through the SDK. The crate is split in two.

**`torchsnap-gadget-ui`** keeps what an author uses and what both sides
share: commands and effects (`cmd`), the rows of a search (`item`), views
and their subscriptions (`view`, `sub`), `excerpt`, `matcher`, `highlight`,
`limits`, `link`, `extension_arg`, the JSON text of a tree (`wire`) and the encoders
(`encode`). The primitives, the components and the text helpers are in the
kit, `torchsnap-ui-kit`, which both crates use.

**`torchsnap-gadget-ui-host`** (`gadgets/gadget-ui-host`) holds the check of
a tree (`decode`, `primitive_check`), which refuses the placements the kit's
stop walk (`torchsnap_ui_kit::stops`) refuses, the index of a checked tree
(`index`), the check of rows and the rows it passes (`rows`, `valid_rows`),
and the report types `Caps`, `RefusalKind` and `Refusal`. It
depends on `torchsnap-gadget-ui` and `torchsnap-ui-kit` and on no other
crate of the workspace (`UI_HOST_MAY_USE`). The gadget runtime, the host
API and the app depend on it, the gadget host and the built-in gadgets in
their tests, and the SDK's `testing` feature.

Reading a tree is the trait `FromWire` of the host crate, because an
inherent impl cannot live in another crate: `from_wire` decodes and checks
a tree as its `Root`, a `Primitive` for a view or a stats tree and an
`InlineTree` for an inline view. `index` indexes a checked tree for the
host's tables, and `validate_results` checks the rows of a search response.
`torchsnap_gadget_sdk::testing` re-exports the host names that gadget tests
read: `Caps`, `validate_results`, `FromWire`, `Root` and `index`.
`torchsnap_gadget_sdk::model` is the model crate's module with or without
the `testing` feature, so a gadget's production code cannot name a host
type.

`Caps::HOST` reads two numbers of the author side: `MAX_SECTIONS` from the
model crate's `limits` and `MAX_LINE_GRAPHEMES` from the kit's `text`, where
`clean_line` and `cut_graphemes` are too.

**No gadget depends on `torchsnap-gadget-ui-host`.** The SDK names it only
as an optional dependency that its `testing` feature turns on. Two tests of
the architecture test enforce this:

- `CRATE_RULES` in `dependencies.rs` bans every other `torchsnap-*` crate
  for the host crate except `torchsnap-gadget-ui` and `torchsnap-ui-kit`,
  and `torchsnap-gadget-ui` keeps its ban on every `torchsnap-*` crate
  except the kit and `torchsnap-link`, so the model crate cannot reach the host crate. The
  `torchsnap-*` bans of `torchsnap-ui`, `torchsnap-gadget-sql` and
  `cargo-torchsnap` cover the host crate, as none of their allowed
  lists names it. The host crate is on the rows of `torchsnap-gadget-services` and
  `torchsnap-gadget-runtime` in `CORE_FAMILY_LAYERS`.
- `manifests.rs` reads `Cargo.toml` of every crate in `gadgets/`, because
  the resolve graph of the root workspace holds no gadget. A crate other
  than `gadget-sdk` that names the host crate in any table fails. The SDK
  fails when it names the crate outside `[dependencies]`, without
  `optional = true`, or when a feature besides `testing` turns it on.

Items that the host crate reads from the model crate and the kit are `pub`:
`wire::TreeJson`, the `limits`, `model::Item` and `model::Results` of the
model crate, and the kit's `stops`, `path`, `text::clean_text`,
`text::cut_graphemes`, `text::is_blank` and `Slot::wire_name`. The matches
over `Icon` and `Slot` in the host crate have no wildcard arm, so a new
case is a build error there.

Measured on release builds in `gadgets/` with plain `cargo build
--release`, the split changed the size of `calculator_gadget.wasm` from 2
266 690 to 2 267 383 bytes and of `awake_gadget.wasm` from 397 171 to 397
168 bytes. Before the split, the symbols of `awake_gadget.wasm` held no
function of the validator and `calculator_gadget.wasm` held four, one of
them `clean_line`, which the matcher of `filter` calls: fat LTO had removed
the host side from the gadgets already. `cargo tree -p calculator-gadget
--target wasm32-wasip2` lists no `torchsnap-gadget-ui-host`. The doc tests
of the validated types name `torchsnap_gadget_ui_host`, and each fails for
the reason its comment gives (E0451, E0639 or E0616).

## Consequences

A gadget's dependency tree for `wasm32-wasip2` holds no validator. The
boundary between what an author sees and what only the host does is a crate
boundary, and a gadget cannot name a validator type.

Each node kind has one description, the serde type. The encoder and the decoder
come from it.

Every gadget of the workspace and every test fixture is rebuilt for the new
interface. On the `wasm32-wasip2` release build, `awake_gadget.wasm` went from
397 168 to 408 163 bytes and `calculator_gadget.wasm` from 2 267 383 to
2 340 295 bytes. Neither holds a function of a `Deserialize` implementation of
`torchsnap-gadget-ui`, of `serde_path_to_error` or of
`torchsnap-gadget-ui-host`. `calculator_gadget.wasm` holds the matcher code of
`nucleo-matcher`, which its `filter` call uses. `awake_gadget.wasm` holds two
vector growth functions named after that crate and nothing else of it.

The new dependency is `serde_path_to_error` 0.1.20 in both lockfiles.
`cargo metadata` lists its licence as `MIT OR Apache-2.0`.

Tests that built a node table by hand build JSON. Tests that asserted a repair
listed above assert a refusal with its path.

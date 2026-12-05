# 112. Split gadget-ui into an author crate and a host crate

Date: 2026-11-25

## Status

Accepted

Amends [100. Evolve the gadget interfaces additively in two packages and check every change against the released copy](0100-evolve-the-gadget-interfaces-additively-in-two-packages-and-check-every-change-against-the-released-copy.md) (the placement rules live in `gadgets/gadget-ui-host`)

Amended by [113. Send the gadget UI tree as strict JSON](0113-send-the-gadget-ui-tree-as-strict-json.md)

## Context

`torchsnap-gadget-ui` held both sides of gadget UI. The author side is the
node types and the builders. The host side is the
validator that checks the tree of an untrusted gadget, the validated tree
and the placement rules. ADR 113 sends the tree as JSON text. Every gadget linked the whole
crate through the SDK.

## Decision

The crate is split in two.

**`torchsnap-gadget-ui`** keeps what an author uses and what both sides
share: commands and effects, items and inlines, the node types and
builders, `geometry`, `layout`, `excerpt`, `filter`, `limits`, `link`,
`highlight`, `text`, the JSON text of a tree `wire`, the encoders and the
serde types of the nodes. The
module `geometry` stays here because the nodes, the collection builders
and the wire names use it, and the SDK, core and the launcher compute the
same positions from it.

**`torchsnap-gadget-ui-host`** (`gadgets/gadget-ui-host`) holds the
check of a tree (`decode`, `primitive_check`), which refuses the
placements the kit's stop walk (`torchsnap_ui_kit::stops`) refuses, the
index of a checked tree (`index`), the check of rows and the rows it
passes (`rows`, `valid_rows`), and the report types `Caps`, `Checked`,
`Diagnostic` and `Refusal`. It depends on `torchsnap-gadget-ui` and
`torchsnap-ui-kit` and on no other crate of the workspace
(`UI_HOST_MAY_USE`). The gadget runtime, the host API and the app
depend on it, the gadget host and the built-in gadgets in their tests,
and the SDK's `testing` feature.

Reading a tree is the trait `FromWire` of the host crate, because an
inherent impl cannot live in another crate: `from_wire` decodes and
checks a tree as its `Root`, a `Primitive` for a view or a stats tree and
an `InlineTree` for an inline view. `index` indexes a checked tree for
the host's tables, and `validate_results` checks the rows of a search
response. `torchsnap_gadget_sdk::testing` re-exports the host names that
gadget tests read: `Caps`, `validate_results`, `FromWire`, `Root` and
`index`. `torchsnap_gadget_sdk::model` is the model crate's module with
or without the `testing` feature, so a gadget's production code cannot
name a host type.

Two numbers the author side needs moved to `limits`: `SECTIONS` and
`LINE_GRAPHEMES`, which `Caps::HOST` reads. `clean_line` and
`cut_graphemes` moved to `text`.

**No gadget depends on `torchsnap-gadget-ui-host`.** The SDK names it
only as an optional dependency that its `testing` feature turns on. Two
tests of the architecture test enforce this:

- `CRATE_RULES` in `dependencies.rs` bans every other `torchsnap-*`
  crate for the host crate except `torchsnap-gadget-ui`, and
  `torchsnap-gadget-ui` keeps its ban on every `torchsnap-*` crate, so
  the model crate cannot reach the host crate. The host crate is on the
  ban lists of `torchsnap-ui`, `torchsnap-gadget-sql` and
  `torchsnap-gadget-tool`, and on the rows of `torchsnap-host-api` and
  `torchsnap-gadget-runtime` in `CORE_FAMILY_LAYERS`.
- `manifests.rs` reads `Cargo.toml` of every crate in `gadgets/`, because
  the resolve graph of the root workspace holds no gadget. A crate other
  than `gadget-sdk` that names the host crate in any table fails. The SDK
  fails when it names the crate outside `[dependencies]`, without
  `optional = true`, or when a feature besides `testing` turns it on.

## Measurements

Release builds in `gadgets/` with plain `cargo build --release`.

| | Before | After |
|---|---|---|
| `calculator_gadget.wasm` | 2 266 690 bytes | 2 267 383 bytes |
| `awake_gadget.wasm` | 397 171 bytes | 397 168 bytes |
| clean build of `calculator-gadget` (fresh target directory, 4 jobs) | 12.5 s wall, 11.3 s user | 14.6 s wall, 11.6 s user |

The size effect is about zero. Before the split, the symbols of
`awake_gadget.wasm` held no function of `validate`, `valid`,
`valid_view`, `vocabulary` or `report`, and `calculator_gadget.wasm` held
four functions of `validate`, one of them `clean_line`, which the
matcher of `filter` calls. Fat LTO had removed the host side from the
gadgets already. The symbols were read with `wasm-tools print`. The
wall-clock times were taken while other builds ran on the machine, so
they differ by more than the user times do.

After the split, `cargo tree -p calculator-gadget --target wasm32-wasip2`
lists no `torchsnap-gadget-ui-host`, and for the host target the crate is
reached only through the SDK as a dev-dependency of the gadget.

## Consequences

A gadget's dependency tree for `wasm32-wasip2` no longer contains the
validator. The boundary between what an author sees and what only the
host does is a crate boundary, and a gadget cannot name a validator
type.

Items that the host crate reads from the model crate and the kit are
`pub`: `wire::TreeJson`, the `limits`, `model::Item` and
`model::Results` of the model crate, and the kit's `stops`, `path`,
`text::clean_text`, `text::cut_graphemes`, `text::is_blank` and
`Slot::wire_name`. `Icon` and `Slot` are `#[non_exhaustive]`, so the
matches over them in the host crate have a wildcard arm each.

The tests that call the validator moved with it. The tests that read the
counters of the excerpt and the matcher, which exist in the test build of
the model crate only, stay in `torchsnap-gadget-ui`
(`excerpt_counters_tests.rs`).

The doc tests of the validated types now name `torchsnap_gadget_ui_host`;
before they had no import of `model` and failed to compile for that reason.
Each now fails for the reason its comment gives (E0451, E0639 or E0616).

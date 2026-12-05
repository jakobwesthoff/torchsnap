# 96. Evolve the gadget interfaces additively in two packages and check every change against the released copy

Date: 2026-11-24

## Status

Accepted

Amends [88. Declare the gadget API in the manifest and check it before a gadget starts](0088-declare-the-gadget-api-in-the-manifest-and-check-it-before-a-gadget-starts.md)
(the interface gate judges every import by package and interface)

Amends [56. Version the WIT contract and both gadget SDKs in lockstep](0056-version-the-wit-contract-and-both-gadget-sdks-in-lockstep.md) (two WIT packages, each with its own next minor)

Amends [38. WASM plugin HTTP API](0038-wasm-plugin-http-api.md) (its "no catch-all" rule for error variants)

Amended by [100. Take search prefixes from gadget code and remove the 0.7 gadget interfaces](0100-take-search-prefixes-from-gadget-code-and-remove-the-0-7-gadget-interfaces.md)

Amended by [106. Send the gadget UI tree as strict JSON between an author crate and a host crate](0106-send-the-gadget-ui-tree-as-strict-json-between-an-author-crate-and-a-host-crate.md)

## Context

The 0.3 WIT was one package, `torchsnap:gadget@0.3.0`, and the package
version is part of every interface name, so one bump renames all of
them. Its world exported `lifecycle`, `search`, `messaging` and `tasks`,
and every gadget had to implement all of them. Four things break a built
gadget when the WIT grows:

- wasmtime compares types exactly. A new case in a variant, enum or
  flags, or a new field in a record, stops a gadget built before it from
  loading, even within one version line. The 0.3 WIT already had closed
  types that grew (`entry-icon`, `post-action`, `entry-actions`,
  `query-response`).
- Every export of the world is required.
- The host registers one world.
- The gate in `interface_gate.rs` looks only at the `torchsnap:gadget/`
  prefix, and a call without a provisioned capability panics the host.

The gadget UI of ADR 78 adds a tree, events, effects and subscriptions
that keep growing.

A gadget built against one release has to keep loading until the API
declares a new major version. Nothing compared a change of the WIT with
what a release shipped, and nothing covered the manifest, which gadgets depend on as much as the WIT.

At `0.x` the runtime matches an import of a package only to the same
minor, so every minor refuses the gadgets of the previous minor. That
refusal is the rule of the version scheme and is not what the check
records.

## Decision

**Two packages.** The API is two packages, both at `0.12.0`.
`torchsnap:host` holds the 14 services a gadget imports (`logging`,
`clipboard`, `sql-storage`, `frecency`, `settings`, `opener`, `requests`,
`http`, `filesystem`, `assets`, `command`, `platform`, `path-resolver`,
`website-metadata`). It lives in
`gadgets/gadget-sdk/wit/deps/host/` and uses no gadget type.
`torchsnap:gadget` holds `tree`, `ui-types`, `catalog`, `ui-host`,
`lifecycle`, `gadget-events`, `query` and `ui`, and the `gadget` world.
No package uses a type from the other, and an export whose signature uses
a type lives in the package that defines it. `website-metadata`'s
`favicon` is an optional asset reference for that reason.

**Only `lifecycle` is required.** `lifecycle` has `enable` and `disable`
and is the one required export. The host loads `gadget-events`, `query`
and `ui` when the component has them. It checks each present interface on
its own and names the interface in the error when its types differ. A
call for an export the component lacks is a no-op for events and an empty
answer for `query`. The SDK's world exports all of them with defaults, so
a gadget writes only what it uses.

**Effects.** `gadget-events.update` and `ui.update` answer with one list
of `effect` values per command (`dismiss`, `close-view`, `open-view`,
`open-settings`, `show-message`, `set-query`, `select`, `rerun-query`,
`report-problem`, `clear-problem`, `extension`). The host honours each
effect for the entry point it came from, drops the others and writes one
warn record per call that dropped some.

**The interface gate fails closed.** It judges every import by package and
interface, for every `torchsnap:*` package, and skips only `wasi:`
imports. It lets through `logging`, `platform`, `assets`, `requests`,
`settings` and `frecency`. It requires the
capability of the same name for the other eight host services
(`clipboard`, `sql-storage`, `opener`, `filesystem`, `path-resolver`,
`http`, `command`, `website-metadata`) and refuses every other name. A
versioned `torchsnap:*` import of another `major.minor` is reported as an
API mismatch before its name is judged.

**Additive changes within a major.** From the third-party readiness step
on, a major version only gains: new interfaces, new functions in imported
interfaces, new types, new node kinds and fields of the tree types and new
`extension` kinds. An existing record, variant, enum, flags or export
never changes. A gadget built for 1.0 runs on every 1.x host without a
translation layer. A break, if one is ever due, is a new major, and what
happens to older gadgets is decided then.

**What grows is open.** A closed list cannot gain an option, since
wasmtime compares case counts exactly. So:

- The tree crosses WIT as JSON text. Each node kind is one serde type, and
  kinds and fields are the variants and fields of those types. Within a
  major they only grow (ADR 106).
- Typed lists of events, effects and subscriptions carry an `extension`
  case from the first release. A kind added later travels as an
  extension with a kind name and arguments, and a gadget receives it
  only when it asked for it.
- Records that may grow end in `props: list<prop>` from 1.0 on, the
  records of the host package that gadgets receive, such as
  `http-response` and `frecency-item`, included. Before 1.0 a record has no
  such list, and new data takes a typed field of its own.
- The closed types that remain are those that never grow: the value
  kinds of an extension argument, `logging.level` and `sql-value`.

**Both packages stay at 0.x until the third-party readiness step.** Each
step that changes a package's WIT takes that package's next `0.x` minor.
Each such minor breaks gadgets built against the previous one, so the
bundled gadgets, the other gadgets of the `gadgets/` workspace and the
test fixtures are rebuilt in the same step. Both packages become 1.0.0 in
the readiness step, which is the first compatibility promise. It is
tracked in
`01M7V7V4PMH270VXMTR8972F2S-make-both-gadget-packages-1-0-0-with-the-additive-only-promise.md`.
`HOST_GADGET_API` holds the package line each package carries.
`old-api-gadget` stays on the old WIT as the test that a gadget of
another API is refused.

**The contract** is the WIT of both packages,
`gadgets/gadget-manifest/manifest-schema.json` and a corpus: the
manifest of every gadget and every test fixture, and `all-keys.toml`. The
gadget UI tree is not part of it (ADR 106). A copy of the last release lives in
`gadgets/released-api/`. Every `just test` compares the live contract with
it (`crates/torchsnap-core/tests/api_compatibility`).

**The rules.** A finding is named `<rule> <path>`.

- R1 an interface is gone. R2 a function is gone or has another signature.
  R3 a named type is gone or has another shape; a type is compared with
  the interface that defines it, so a `use` that points at another
  interface's type of the same name is a change.
- R4 an interface the world exports has a function the release lacks. The
  host looks up every function of an exported interface when it loads a
  gadget, so a gadget built before the function stops loading. Growth of
  an export is a new export interface. Additions to an imported interface
  pass the structural rules.
- R5 the world lost an import or an export.
- R6 both packages carry one `major.minor`, the live one is not below the
  released one, and any change of the WIT or the manifest schema
  comes with a higher `major.minor`. A new major is the finding `R6 major`.
- M1 to M4 the manifest schema may only grow in ways an old manifest does
  not notice, and every manifest of the corpus still parses with the
  current parser.

A lint on the live WIT, R7, is no finding and no list can excuse it: every
variant of the host package whose name ends in `-error` has a case
`other(string)`. A host that learns a new way to fail then has a case to
put it in, where without one the new way would need a new case that
breaks every gadget that matches the variant exhaustively.

**A new minor before 1.0 is a hard cut.** At 0.x the runtime matches an
import of a package only to the same minor, so every new minor refuses all
gadgets of the previous one, whatever changed, and a list of structural
breaks against the release changes nothing about whether a gadget built
for it loads. When the released copy is at 0.x and the live contract at
another `major.minor`, the check reports no structural finding (`R1` to
`R5`, `M1` to `M4`) and asks for no entries. The version rules (`R6`) hold
across the cut. `R6 major`, the declaration of 1.0, still takes its entry
against the last 0.x release. An entry against the release the cut leaves
fails, `R6 major` aside. Structural breaks are listed within one minor,
for a patch release, and from 1.0 on, by the rules here.
`release-build` checks the live contract against the copy of the previous
tag with the same rule, so a release of a new minor before 1.0 needs no
entries. The released copy is not reset to the live contract by hand: the
release commit's `just api-snapshot` refreshes it.

**Accepted breaks.** `gadgets/released-api/accepted-breaks.toml` holds one
`[[break]]` per finding, with the release it is made against, the finding
and a reason. An entry names the item its rule reports on, at least: a
package or an interface cannot be accepted wholesale. An entry that
accepts no finding is stale and fails. A version rule is met by a bump and
cannot be accepted, except `R6 major` against a release before 1.0, which
is the declaration of 1.0. An entry against a release from 1.0 on fails:
from there a break is a new major, which first changes this guard. The
file holds no entries now.

**The release.** The release commit runs `just api-snapshot` and commits
the result with the version bump. `release-build` refuses a copy that
differs from the live contract and checks the live contract against the
copy the previous tag shipped; a tag from before the directory existed has
none, so the check reads the copy of the commit that added it. The copy is
the contract at 0.10.0 until the first release from this branch ships.

**A newer API.** A gadget that imports a `torchsnap:host` or
`torchsnap:gadget` interface of a version above the host's gets the
message that it needs a newer Torchsnap, as one that declares a newer
`api` does. The hand-written fixture `newer-api-gadget`, which imports
`torchsnap:host/requests@0.999.0`, pins it.

## Consequences

- Until 1.0.0 every WIT change to a package breaks the gadgets built
  against the previous minor of it. The lockstep rebuild is the cost of
  each such step. Gadgets built for `0.3` fail to load with the "rebuild"
  message.
- A gadget that calls a host service newer than its host fails to link,
  and the manifest's `api` refusal reports it as needing a newer
  Torchsnap. Gadgets that do not call that service run on both.
- A structural break of the gadget API within one minor, in a patch
  release or from 1.0 on, fails `just test` until it is fixed or listed
  with its reason. A new minor before 1.0 needs no entries, and `just
  test` passes against the 0.10.0 copy without them.
- Every error variant of the host package ends in `other(string)`, and the
  lint R7 fails a variant that does not. `http-error` has `other(string)`
  as well, where ADR 38 gave it no catch-all variant.
- A test reads every import of the world from the WIT files and fails when
  the gate does not classify one.
- Interface names in the world must avoid WIT keywords.

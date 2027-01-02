# 26. Version the gadget API in lockstep, declare it in the manifest and evolve the interfaces additively in two packages

Date: 2026-09-25

## Status

Accepted

Amends [6. Dispatch entry actions through gadget commands in fixed slots](0006-dispatch-entry-actions-through-gadget-commands-in-fixed-slots.md)

Amends [20. Gate opener and HTTP calls by manifest allowlists and leave a gadget's own assets ungated](0020-gate-opener-and-http-calls-by-manifest-allowlists-and-leave-a-gadget-s-own-assets-ungated.md)

Amended by [35. Build gadget UI from layout primitives shared by host and SDK and show one inline view above the results](0035-build-gadget-ui-from-layout-primitives-shared-by-host-and-sdk-and-show-one-inline-view-above-the-results.md): a search answers with two trees, the rows and an inline view, and gadget UI is made of layout primitives.

Amended by [47. Take search prefixes from gadget code and remove the 0.7 gadget interfaces](0047-take-search-prefixes-from-gadget-code-and-remove-the-0-7-gadget-interfaces.md): the old interfaces of the gadget package are gone, and a gadget's prefixes come from `query.describe`.

Amended by [50. Send the gadget UI tree as strict JSON between an author crate and a host crate](0050-send-the-gadget-ui-tree-as-strict-json-between-an-author-crate-and-a-host-crate.md): the UI tree is JSON text with one serde type per primitive, and the check against the released copy leaves it out.

Amended by [16. Give the gadget API its shape and name the manifest ids and permissions](0016-give-the-gadget-api-its-shape-and-name-the-manifest-ids-and-permissions.md): `http` and `command` are interfaces of their own, effects are one flat list, and no record ends in a property list before 1.0.

Amended by [75. Watch and write the clipboard of macOS and Linux through one platform service](0075-watch-and-write-the-clipboard-of-macos-and-linux-through-one-platform-service.md): the gadget API moves from 0.16 to 0.17, as `clipboard.write` replaces `write-text`.

Amended by [96. Name where an icon comes from by its type on the wire, in the manifest and in the host](0096-name-where-an-icon-comes-from-by-its-type-on-the-wire-in-the-manifest-and-in-the-host.md): the gadget API moves from 0.17 to 0.18, as an icon names its origin by type.

Amended by [116. Hand large content to gadgets as blobs](0116-hand-large-content-to-gadgets-as-blobs.md): the interface `blobs` hands large content to gadgets and needs no permission, and the gadget API moves from 0.18 to 0.19.

Amended by [143. End every call the user starts in one place and call its failure fail](0143-end-every-call-the-user-starts-in-one-place-and-call-its-failure-fail.md): the effect `show-message` is called `fail`, and the gadget API moves from 0.19 to 0.20.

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

The gadget UI of ADR 35 adds a tree, events, effects and subscriptions
that keep growing.

A gadget built against one release has to keep loading until the API
declares a new major version. Nothing compared a change of the WIT with
what a release shipped, and nothing covered the manifest, which gadgets depend on as much as the WIT.

At `0.x` the runtime matches an import of a package only to the same
minor, so every minor refuses the gadgets of the previous minor. That
refusal is the rule of the version scheme and is not what the check
records.

A component built against another version of the WIT packages fails at
instantiation, because the host's linker has no implementation for an
import name with that version. A WIT package at `0.x` is incompatible
with every other minor version. The message the user saw was
`component imports instance 'torchsnap:gadget/clipboard@0.1.0', but a
matching implementation was not found in the linker`. The manifest had
no field for the WIT version.

`cargo torchsnap build` writes `api` into every manifest it packs, and all
gadgets of the repository declare it. Only a hand-packed archive can lack
it. Recovering the version of such an archive from the text of wasmtime's
link error and from the names of the component's imports and exports
meant a parser of another library's error text, which changes whenever
wasmtime rewords a message.

## Decision

**Two packages.** The API is two packages, both at `0.16.0`.
`torchsnap:host` holds the services a gadget imports, such as `logging`,
`clipboard`, `sql-storage`, `requests` or `http`. It lives in
`gadgets/gadget-sdk/wit/deps/host/` and uses no gadget type.
`torchsnap:gadget` holds `tree`, `ui-types`, `catalog`, `ui-host`,
`lifecycle`, `gadget-events`, `query` and `ui`, and the `gadget` world.
The two WIT packages and the Rust SDK crate `torchsnap-gadget-sdk` share one
version number, and whenever any of them changes incompatibly all three move to
the same new version.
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

**Effects.** `gadget-events.update` and `ui.update` answer with one flat
list of `effect` values (`dismiss`, `close-view`, `open-view`,
`open-settings`, `show-message`, `set-query`, `select`, `rerun-query`,
`report-problem`, `clear-problem`, `extension`). The host honours each
effect for the entry point it came from and drops the others; how it
drops an `extension` it does not know is ADR 16.

**The interface gate fails closed.** It judges every import by package and
interface, for every `torchsnap:*` package, and skips only `wasi:`
imports. It lets through `logging`, `platform`, `assets`, `requests`,
`settings` and `frecency`. It requires the
capability of the same name for every other host service, such as
`clipboard`, `filesystem` or `http`, and refuses every other name. It
judges an import by its package and interface only and reads no version
out of it.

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
  major they only grow (ADR 50).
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

**The manifest declares the API.**

`api` is a required key of the `[gadget]` table: the `major.minor` of
the WIT packages the component was built against, such as
`api = "0.16"`. Both packages (`torchsnap:host` and `torchsnap:gadget`)
carry the same one. A value that is not `major.minor` fails the manifest
load. A manifest without it fails to load with a message that names the
key and says that `cargo torchsnap build` writes it.
`manifest-schema.json` lists the key as required.

The host judges the declared `api` and nothing else, against its own
gadget API (`HOST_GADGET_API`, `0.16`). The declared version runs when it
equals the host's `major.minor`. It compares:

- The manifest parser reads the `[gadget]` header and `api` first and the
  settings page last. A gadget this host cannot run gets
  the message below and not an error about its settings page.
- `Gadget::enable` of a WASM gadget compares before the component is
  instantiated. A mismatch fails the enable, and Settings show the
  message under the gadget's switch (ADR 12).
- The install review compares the incoming manifest and refuses a
  mismatch with the same message as its reason.

The message the user sees says what the user can do. For an older API
it reads "<Gadget> was made for an older version of Torchsnap. Install
an updated version of the gadget." For a newer one it reads "<Gadget>
needs a newer version of Torchsnap. Update Torchsnap." The versions go
to the log for the gadget's developer, as a warn record: "built for
gadget API X, this Torchsnap needs 0.16, rebuild the gadget against the
current SDK", or "built for gadget API X, this Torchsnap supports up to
0.16, update Torchsnap".

The host does not read a version out of an import name, an export name or
wasmtime's error text. A component that declares the host's `api` but
imports another version of an interface fails to link, and wasmtime's
message names the import. The rule that from 1.0 on a minor runs on every
later host minor, and a message such as "this Torchsnap runs 1.0 to 1.4",
are not in the code; they return with 1.0.

`just build-gadget` runs `cargo torchsnap build`, which writes the
`major.minor` of the SDK version the gadget crate resolves into the
gadget's `manifest.toml` before the archive is packed. The manifests of the gadgets in the repository
carry it.

**The contract** is the WIT of both packages,
`gadgets/gadget-manifest/manifest-schema.json` and a corpus: the
manifest of every gadget and every test fixture, and `all-keys.toml`. The
gadget UI tree is not part of it (ADR 50). A copy of the last release lives in
`gadgets/released-api/`. Every `just test` compares the live contract with
it (`crates/torchsnap-gadget-host/tests/api_compatibility`).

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
none, so the check reads the copy of the commit that added it.

## Consequences

- Until 1.0.0 every WIT change to a package breaks the gadgets built
  against the previous minor of it. The lockstep rebuild is the cost of
  each such step.
- An archive without `api` is refused at load and in the install review
  with a message the author can act on.
- A gadget whose manifest contradicts its component (the right `api`, an
  import of another minor) gets wasmtime's link error instead of the
  "update" or "rebuild" sentence.
- A gadget that calls a host service newer than its host fails to link,
  and the manifest's `api` refusal reports it as needing a newer
  Torchsnap. Gadgets that do not call that service run on both.
- A structural break of the gadget API within one minor, in a patch
  release or from 1.0 on, fails `just test` until it is fixed or listed
  with its reason. A new minor before 1.0 needs no entries.
- Every error variant of the host package ends in `other(string)`, and the
  lint R7 fails a variant that does not.
- A test reads every import of the world from the WIT files and fails when
  the gate does not classify one.
- Interface names in the world must avoid WIT keywords.
- A test pins the host's constant to the package line of both WIT files.
- The tool test over the repository's manifests requires `api` in every one
  and no key the host does not read.
- A bump of the gadget API changes the `api` of every fixture manifest and of
  the manifests that tests write inline. The tests that load them fail with
  the "newer" or "older" message until they follow.

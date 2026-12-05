# 126. Check every change of the gadget API against the released copy

Date: 2026-11-24

## Status

Accepted

Amends [38. WASM plugin HTTP API](0038-wasm-plugin-http-api.md) (its "no catch-all" rule for error variants)

Amended by [135. Split gadget-ui into an author crate and a host crate](0135-split-gadget-ui-into-an-author-crate-and-a-host-crate.md)

Amended by [136. Send the gadget UI tree as strict JSON](0136-send-the-gadget-ui-tree-as-strict-json.md)

## Context

A gadget built against one release has to keep loading until the API declares a
new major version. Until now nothing compared a change of the WIT with what a
release shipped, and nothing covered the vocabulary of the gadget UI or the
manifest, which gadgets depend on as much as the WIT.

At `0.x` the runtime matches an import of a package only to the same minor, so
every minor refuses the gadgets of the previous minor. That refusal is the
rule of the version scheme and is not what the check records.

## Decision

**The contract** is the WIT of both packages, `gadgets/gadget-ui-host/vocabulary.json`,
`gadgets/gadget-manifest/manifest-schema.json` and two corpora: the manifest of
every gadget and every test fixture, and `all-keys.toml`; and the hand-written
trees of `gadgets/released-api/trees/`, which the live host has to decode. A copy of the last
release lives in `gadgets/released-api/`. Every `just test` compares the live
contract with it (`crates/torchsnap-core/tests/api_compatibility`).

**The rules.** A finding is named `<rule> <path>`.

- R1 an interface is gone. R2 a function is gone or has another signature.
  R3 a named type is gone or has another shape; a type is compared with the
  interface that defines it, so a `use` that points at another interface's
  type of the same name is a change.
- R4 an interface the world exports has a function the release lacks. The host
  looks up every function of an exported interface when it loads a gadget, so
  a gadget built before the function stops loading. Growth of an export is a
  new export interface.
- R5 the world lost an import or an export.
- R6 both packages carry one `major.minor`, the live one is not below the
  released one, and any change of the WIT, the vocabulary or the manifest
  schema comes with a higher `major.minor`. A new major is the finding `R6 major`.
- V1 to V4 the vocabulary may only loosen: types and fields stay, closed
  sets and the kinds of a tagged enum only grow, a field added to a released
  type is optional, a root stays an object, and a kind's placement never
  tightens. The vocabulary is the JSON Schema of the roots of the tree and is
  generated from the types (ADR 136).
- M1 to M4 the manifest schema may only grow in ways an old manifest does not
  notice, and every manifest of the corpus still parses with the current parser.

A lint on the live WIT, R7, is no finding and no list can excuse it: every
variant of the host package whose name ends in `-error` has a case
`other(string)`. A host that learns a new way to fail then has a case to put
it in, where without one the new way would need a new case that breaks every
gadget that matches the variant exhaustively.

**Accepted breaks.** `gadgets/released-api/accepted-breaks.toml` holds one
`[[break]]` per finding, with the release it is made against, the finding and a
reason. An entry names the item its rule reports on, at least: a package or an
interface cannot be accepted wholesale. An entry that accepts no finding is
stale and fails. A version rule is met by a bump and cannot be accepted, except
`R6 major` against a release before 1.0, which is the declaration of 1.0. An
entry against a release from 1.0 on fails: from there a break is a new major,
which first changes this guard. Entries against older versions stay as history.

**The release.** The release commit runs `just api-snapshot` and commits the
result with the version bump. `release-build` refuses a copy that differs from
the live contract and checks the live contract against the copy the previous
tag shipped; a tag from before the directory existed has none, so the check
reads the copy of the commit that added it. The copy is the contract at 0.10.0
until the first release from this branch ships.

**A newer API.** A gadget that imports a `torchsnap:host` or `torchsnap:gadget`
interface of a version above the host's gets the message that it needs a newer
Torchsnap, as one that declares a newer `api` does. The hand-written fixture
`newer-api-gadget`, which imports `torchsnap:host/requests@0.999.0`, pins it.

## Consequences

- A change of the gadget API that breaks a released gadget fails `just test`
  until it is fixed or listed with its reason.
- [93. Declare the gadget API in the manifest and check it before a gadget starts](0093-declare-the-gadget-api-in-the-manifest-and-check-it-before-a-gadget-starts.md)
  and [115. Evolve the gadget interfaces additively in two packages](0115-evolve-the-gadget-interfaces-additively-in-two-packages.md)
  state the version rule and the build check as built here.
- ADR 38 gave `http-error` no catch-all variant. It has `other(string)`, as
  every error variant of the host package has.

# 56. Require api in a gadget manifest and judge it alone

Date: 2026-12-03

## Status

Accepted

Amends [26. Version the gadget API in lockstep, declare it in the manifest and evolve the interfaces additively in two packages](0026-version-the-gadget-api-in-lockstep-declare-it-in-the-manifest-and-evolve-the-interfaces-additively-in-two-packages.md)

## Context

ADR 26 made `[gadget] api` optional. For a manifest without it the host
recovered the version from other places: from the text of wasmtime's link
error, from the names of the component's imports (the interface gate) and
from the names of its exports. Three call sites searched a text for
`torchsnap:gadget/` or `torchsnap:host/`, cut out the interface name and the
version after `@` and judged it, with a guard at each site against a package
name found in the middle of a message.

`cargo torchsnap build` writes `api` into every manifest it packs, and all
gadgets of the repository declare it. Only a hand-packed archive can lack it.
For that case the host kept a parser of another library's error text, which
changes whenever wasmtime rewords a message, three fixture gadgets
(`old-api-gadget`, `previous-api-gadget`, `newer-api-gadget`) and the rules
of a 1.0 that does not exist yet.

## Decision

`api` is a required key of `[gadget]`. A manifest without it fails to load
with a message that names the key and says that `cargo torchsnap build`
writes it. `manifest-schema.json` lists the key as required.

The host judges the declared `api` and nothing else. `check` takes the
declaration as a `&str`, and the declared version runs when it equals the
host's `major.minor`. Older and newer give the two messages of ADR 26. The
rule that from 1.0 on a minor runs on every later host minor, and the message
"this Torchsnap runs 1.0 to 1.4", are not in the code. They return with 1.0.

The host no longer reads a version out of an import name, an export name or
wasmtime's error text. `from_linker_error`, `foreign_api_export`, the typed
mismatch of the interface gate and the text search in the bridge are removed.
The gate judges an import by its package and interface only. A component that
declares the host's `api` but imports another version of an interface fails to
link, and wasmtime's message names the import.

The three fixture gadgets and their tests are removed. The test of the
runtime that a failed instantiation keeps the linker error below its own
context builds a component that imports an instance the host does not offer.

Every manifest that declares no `api` gets one: the fixtures of the runtime
tests and of the SDK tests, and the manifests that tests write inline.

## Consequences

- An archive without `api` is refused at load and in the install review
  with a message the author can act on, where it used to start or fail with
  a guessed version.
- A gadget whose manifest contradicts its component (the right `api`, an
  import of another minor) gets wasmtime's link error instead of the
  "update" or "rebuild" sentence.
- The manifest rule is a break against the released copy of the gadget API,
  which the compatibility check does not report across the cut from 0.10 to
  0.12 (ADR 26). No version bump is needed, as 0.12 is not released.
- A bump of the gadget API changes the `api` of every fixture manifest and of
  the manifests that tests write inline. The tests that load them fail with
  the "newer" or "older" message until they follow.

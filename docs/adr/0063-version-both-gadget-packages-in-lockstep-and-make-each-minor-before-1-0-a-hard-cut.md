# 63. Version both gadget packages in lockstep and make each minor before 1.0 a hard cut

Date: 2026-09-25

## Status

Accepted

## Context

The gadget API is what a gadget and Torchsnap use to call each other. It is
written in WIT, the interface language of WebAssembly components, and WIT
sorts interfaces into packages. Each package has a version, and the version
is a part of the name of every interface in it, such as
`torchsnap:host/clipboard@0.20.0`.

Users keep their gadgets when they update Torchsnap. So the API needs a rule
for which gadgets still run after it has changed.

Part of the answer is given. Wasmtime, the library that runs the gadgets,
finds an interface by its name and version. For a package at 0.x, it takes
each minor version as one that fits no other. So a gadget that was built for
0.19 does not run with 0.20, whatever changed between them.

## Decision

**The API consists of two packages.** `torchsnap:host` has the services that
Torchsnap offers to a gadget, such as `clipboard` or `http`.
`torchsnap:gadget` has what belongs to the gadget's own content, such as
answering a search, publishing its entries or showing a view, and the types
for it. Neither uses a type of the other.

**Both have the same version, and so has the SDK for Rust.** When one of
them or the format of the manifest changes, all get the new version, also
for an addition (ADR 65). The manifest of a gadget names this one version as
the API it was built for (ADR 64).

**Before 1.0, each new minor version is a hard cut.** It refuses all gadgets
of the version before. So a change may also rename or remove something, and
Torchsnap keeps nothing for older gadgets. All gadgets in the repository are
built again in the same step.

**Version 1.0 is the first promise.** From then on the API only grows within
a major version: new interfaces, new functions in the interfaces that a
gadget calls, new types. What exists stays as it is, and a gadget built for
1.0 runs on every later 1.x without a layer that translates. ADR 32 says how
types leave room for that. Some types that may grow have no such room yet.
How the API can grow without breaking gadgets that do not use the changed
part is an open question, in
`01MB3X8ZKXF22PTHM2J9RS6BBV-decide-how-the-gadget-api-can-grow-without-breaking-gadgets-that-do-not.md`.

A change that breaks this needs a new major version. What happens to older
gadgets then is decided when it comes to that.

Both packages become 1.0 at the same time, as a step of its own. It is
tracked in
`01M7V7V4PMH270VXMTR8972F2S-make-both-gadget-packages-1-0-0-with-the-additive-only-promise.md`.

## Consequences

- Until 1.0, each change of the API costs every gadget author a new build,
  and users need the new version of each gadget.
- A new version also goes into the manifests of all gadgets and test
  fixtures, as they name the API they were built for. Until then, the tests
  that load them fail with a message about the version.
- Tests hold the versions together: one compares the SDK and both packages,
  another compares the version the host checks gadgets against.

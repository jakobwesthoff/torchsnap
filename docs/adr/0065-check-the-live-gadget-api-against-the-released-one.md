# 65. Check the live gadget API against the released one

Date: 2026-09-25

## Status

Accepted

## Context

Gadgets that users have installed were built for a gadget API that we have
released. The gadget API is what a gadget and Torchsnap use to call each
other, and ADR 63 says which changes it may go through. But a change that
breaks those gadgets is easy to miss. All gadgets in the repository are
built from the same sources as Torchsnap, so they still work after it, and
no test of theirs fails.

Gadgets depend on two things: on the WIT files, which describe the functions
and types of the API, and on the manifest, the file in which a gadget
describes itself. A change of either can break them.

## Decision

**The repository keeps a copy of the gadget API as the last release shipped
it, and every `just test` compares the live API with it.** The copy is in
`gadgets/released-api/`. It has the WIT files, the schema of the manifest
and the manifests of all gadgets and test fixtures at that time. The
comparison is the test `api_compatibility` in
`crates/torchsnap-gadget-host/tests/`.

**The check reports each change that an older gadget would notice.**
Examples are an interface that is gone, a function with another signature, a
type with a new field, or a key of the manifest that has become required.
The manifests in the copy also have to load with the manifest parser of
today. The `README.md` beside the copy lists all rules.

One rule is less obvious. A new function in an interface that gadgets offer
to Torchsnap is a break as well, as Torchsnap looks up every function of
such an interface when it loads a gadget. New functions of that kind go into
a new interface.

**Each change of the API needs a higher minor version**, even an addition.
The check fails as long as the version is the same.

**Before 1.0, a new minor version is exempt from everything but the rules on
versions.** It refuses all older gadgets anyway (ADR 63), so a list of what
changed would help nobody. The check looks for breaks within one minor
version, for a patch release, and from 1.0 on.

**A break can be accepted on purpose, one at a time.** It gets an entry with
its reason in `accepted-breaks.toml` beside the copy. An entry names a
single item, so that nobody can accept a whole interface at once. It does
not replace the higher version. An entry that no longer matches a finding of
the check fails too. From 1.0 on there are no exceptions: a break is a new
major version, and whoever makes one has to change the check first.

**The copy changes only with a release.** Whoever makes the release runs
`just api-snapshot`, which makes the live API the new copy. Building a
release then checks two things: the copy is the same as the live API, and
the live API passes the check against the copy of the release before. The
second one matters, because a break could otherwise hide when the copy is
overwritten together with it.

## Consequences

- A change that breaks gadgets within a minor version fails `just test`.
- Nobody updates the copy by hand to make the test pass.
- The step to 1.0 needs an entry of its own, which declares it.
- The check does not cover the elements from which a gadget builds its
  views. They cross as JSON and not as WIT types (ADR 128).

# 115. Evolve the gadget interfaces additively in two packages

Date: 2026-11-20

## Status

Accepted

## Context

The 0.3 WIT is one package, `torchsnap:gadget@0.3.0`, and the package
version is part of every interface name, so one bump renames all of
them. Four things break a built gadget when the WIT grows:

- wasmtime compares types exactly. A new case in a variant, enum or
  flags, or a new field in a record, stops a gadget built before it from
  loading, even within one version line. The 0.3 WIT already has closed
  types that grew (`entry-icon`, `post-action`, `entry-actions`,
  `search-response`).
- Every export of the world is required.
- The host registers one world.
- The gate in `interface_gate.rs` looks only at the `torchsnap:gadget/`
  prefix, and a call without a provisioned capability panics the host.

The gadget UI of ADR 114 adds a tree, events, effects and subscriptions
that keep growing.

## Decision

**Two packages.** `torchsnap:host` holds the services (logging,
clipboard, SQL, settings, HTTP, commands and the rest) and uses no
gadget type. `torchsnap:gadget` holds the model and the exports. No
package uses a type from the other, and an export whose signature uses a
type lives in the package that defines it.

**Only `lifecycle` is required.** `lifecycle` has `enable` and `disable`
and is the one required export. Every other export is optional on the
host side, loaded interface by interface. The SDK's world exports all of
them with defaults, so a gadget writes only what it uses.

**The interface gate fails closed.** It matches package and interface for
every `torchsnap:*` package and rejects an unknown one. It skips only
`wasi:*`.

**Additive changes within a major.** From the third-party readiness step
on, a major version only gains: new interfaces, new functions in imported
interfaces, new types, new names in the tree vocabulary and new
`extension` kinds. An existing record, variant, enum, flags or export
never changes. A gadget built for 1.0 runs on every 1.x host without a
translation layer. A break, if one is ever due, is a new major, and what
happens to older gadgets is decided then.

**What grows is open.** A closed list cannot gain an option, since
wasmtime compares case counts exactly. So:

- Node kinds and their properties are names and property lists. A new
  component is a new name.
- Typed lists of events, effects and subscriptions carry an `extension`
  case from the first release. A kind added later travels as an
  extension with a kind name and properties, and a gadget receives it
  only when it asked for it.
- Records that may grow end in `props: list<prop>`.
- The closed types that remain are those that never grow: the property
  value kinds, `logging.level` and `sql-value`.

A machine-readable vocabulary file and a conformance test check kinds and
properties, since the WIT no longer does.

**Both packages stay at 0.x until the third-party readiness step.**
`torchsnap:host` and `torchsnap:gadget` ship as 0.4.0 in the first step,
and every step that changes a package's WIT takes that package's next
minor. Each such minor breaks gadgets built against the previous one, so
the bundled gadgets, the other gadgets of the `gadgets/` workspace and
the test fixtures are rebuilt in the same step. Both packages become
1.0.0 in the readiness step, which is the first compatibility promise.

**The build check.** From the readiness step, a test compares the WIT
with a copy of the last released WIT kept beside it and fails when an
interface, function, type, field, case or name of the released major
changed or vanished. Additions pass. A release copies the WIT into that
directory.

The steps are tracked from
`01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md`.
The 0.4.0 packages and the optional exports are recorded in
[117. Split the gadget WIT into a host and a gadget package with optional exports](0117-split-the-gadget-wit-into-a-host-and-a-gadget-package-with-optional-exports.md).
The 1.0.0 promise and the build check are
`01M7V7V4PMH270VXMTR8972F2S-make-both-gadget-packages-1-0-0-with-the-additive-only-promise.md`.

## Consequences

Until 1.0.0 every WIT change to a package breaks the gadgets built
against the previous minor of it. The lockstep rebuild is the cost of
each such step.

A gadget that calls a host service newer than its host fails to link,
and the manifest's `api` refusal reports it as needing a newer
Torchsnap. Gadgets that do not call that service run on both.

The error variants of the services (`clipboard-error`, `opener-error`,
`http-error`, `fs-error` and the rest) are closed in 0.3. Before the
readiness step each of them either gets an `other(string)` case or is
confirmed final.

The package split and the `api` check of the manifest change what ADR 56
and ADR 93 describe. The step that ships the 0.4.0 packages amends both.

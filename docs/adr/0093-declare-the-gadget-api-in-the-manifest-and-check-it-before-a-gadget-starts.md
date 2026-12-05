# 93. Declare the gadget API in the manifest and check it before a gadget starts

Date: 2026-11-16

## Status

Accepted

Amends [56. Version the WIT contract and both gadget SDKs in lockstep](0056-version-the-wit-contract-and-both-gadget-sdks-in-lockstep.md) (a gadget names the WIT version it was built for)

## Context

A component built against another version of the WIT package fails at
instantiation, because the host's linker has no implementation for an
import name with that version. A WIT package at `0.x` is incompatible
with every other minor version. The message the user saw was
`component imports instance 'torchsnap:gadget/clipboard@0.1.0', but a
matching implementation was not found in the linker`. The manifest had
no field for the WIT version.

## Decision

The `[gadget]` table of a manifest takes an optional `api`, the
`major.minor` of the WIT package the component was built against, such
as `api = "0.3"`. A value that is not `major.minor` fails the manifest
load.

The host holds its own gadget API, the `major.minor` of its WIT package
(`0.3`), and compares:

- `Gadget::enable` of a WASM gadget compares before the component is
  instantiated. A mismatch fails the enable, and Settings show the
  message under the gadget's switch (ADR 63).
- The install review compares the incoming manifest and refuses a
  mismatch with the same message as its reason.

The message the user sees says what the user can do. For an older API
it reads "<Gadget> was made for an older version of Torchsnap. Install
an updated version of the gadget." For a newer one it reads "<Gadget>
needs a newer version of Torchsnap. Update Torchsnap." The versions go
to the log for the gadget's developer, as a warn record: "built for
gadget API X, this Torchsnap needs 0.3, rebuild the gadget against the
current SDK", or "built for gadget API X, this Torchsnap supports up to
0.3, update Torchsnap".

A manifest without `api` loads as before. When its component fails to
link with an error that names a versioned `torchsnap:gadget/...@X`
import other than the host's own, the host reads `major.minor` from the
import name and shows the same message as for a declared `api`.

`just build-gadget` runs `tools/stamp-gadget-api`, which writes the
`major.minor` of the WIT file's package into the gadget's
`manifest.toml` before the archive is packed. The manifests of the
gadgets in the repository carry the field.

## Consequences

- A test pins the host's constant to the package line of the WIT file.
- A manifest tool test fails when a manifest under `gadgets/` lacks the
  current `api`.

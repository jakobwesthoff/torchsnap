# 86. Keep the crate and dependency tables in the architecture test

Date: 2026-12-27

## Status

Accepted

Amends [33. Build the UI in GPUI and split the host into crates with a fixed layering](0033-build-the-ui-in-gpui-and-split-the-host-into-crates-with-a-fixed-layering.md)

Amended by [122. Write the clipboard history as a WASM gadget that starts empty](0122-write-the-clipboard-history-as-a-wasm-gadget-that-starts-empty.md): the layer of built-in gadgets is gone with the crate `torchsnap-builtin-gadgets`.

## Context

Which crate may depend on which was written in the architecture test, in
ADR 33 and in `docs/development.md`. Only the test is checked, and the
copy in ADR 33 had fallen behind it. A new crate had to be entered in the
ADR as well, or got an ADR of its own.

## Decision

`torchsnap-app` is the only crate that sees the host logic, the platform
and the UI together. The host logic and `torchsnap-platform` do not depend
on each other, and neither depends on GPUI. `torchsnap-ui` knows nothing
of the host logic. The crates a gadget compiles in, or that check a
gadget, know nothing of the host. The host logic is layered, from the
bottom: base, storage, gadget services, the gadget runtime and the
built-in gadgets, the gadget host. Below it are the rule crates in
`gadgets/` that the host shares with the SDK. Only `torchsnap-platform`
and `torchsnap-clipboard` link `objc2` themselves.

`CRATE_RULES` and `CORE_FAMILY_LAYERS` in
`crates/torchsnap-architecture/tests/architecture/dependencies.rs` are the
full table. A new crate or a new edge inside the host logic is an edit
there and needs no ADR. An ADR is needed to change one of the borders
named here. What a crate holds is written in its README.

## Consequences

An edge inside the host logic changes without a decision record, as a line
in a diff.

The test bans a direct dependency on `objc2` for
`torchsnap-gadget-runtime`, `torchsnap-builtin-gadgets` and
`torchsnap-gadget-host` as well.

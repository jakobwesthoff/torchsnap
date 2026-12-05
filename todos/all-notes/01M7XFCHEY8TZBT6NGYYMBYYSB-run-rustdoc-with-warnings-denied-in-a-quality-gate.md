---
title: "Run rustdoc with warnings denied in a quality gate"
kind: chore
component: project
origin: implementation
tags: [gpui-rewrite, tooling]
---
# Run rustdoc with warnings denied in a quality gate

Found by the post-R3 cleanup (2026-11-20): `RUSTDOCFLAGS="-D warnings"
cargo doc` failed on `torchsnap-gadget-sdk` with a redundant explicit
link in `gadgets/gadget-sdk/src/messaging.rs`, and no gate had noticed.
rw-cleanup `c7ff7355` fixes that link. None of `just check`, `just lint`,
`just test` or `just fullcycle` runs rustdoc, so the next broken doc link
also lands unseen.

## Scope

Add a doc step to `just check` or `just fullcycle` that runs
`cargo doc --no-deps` with `RUSTDOCFLAGS="-D warnings"` over the root
workspace and over the `gadgets/` workspace. The cleanup's check ran it
for the SDK as `cd gadgets && RUSTDOCFLAGS='-D warnings' cargo doc
--locked --no-deps -p torchsnap-gadget-sdk --target <host triple>`; the
host triple is needed because `gadgets/.cargo/config.toml` defaults to
`wasm32-wasip2`.

## Done when

- A gate fails on a rustdoc warning in any crate of either workspace.
- The gate passes on the current tree.

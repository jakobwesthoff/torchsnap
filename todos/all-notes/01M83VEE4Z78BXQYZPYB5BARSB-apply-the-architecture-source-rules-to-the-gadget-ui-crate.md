---
title: "Apply the architecture source rules to the gadget-ui crate"
kind: chore
component: project
impact: low
origin: review
tags: [gpui-rewrite, testing]
---
# Apply the architecture source rules to the gadget-ui crate

The sqlfake report (2026-11-21) found that the architecture test's source rules (MPL header on every source file, no print macros that write to a terminal) skip `gadgets/gadget-ui`, although `torchsnap-gadget-host` links that crate (`crates/torchsnap-gadget-host/Cargo.toml` depends on `torchsnap-gadget-ui`).

## Scope

`crates/torchsnap-architecture/tests/architecture/` builds the checked directories in `source_crate_dirs()` from `CRATES` plus `GADGET_WORKSPACE_CRATES`, which lists `gadgets/gadget-sql`, `gadgets/gadget-manifest` and, since the link rule, `gadgets/link` (`workspace.rs`, checked 2026-12-05). `gadgets/gadget-ui`, `gadgets/ui-kit` and `gadgets/gadget-ui-host`, which the app's crates link, are still missing. Add them to `GADGET_WORKSPACE_CRATES` and extend the doc comment above it, which names the SQL, manifest and link rules. Fix whatever the rules then find in `gadgets/gadget-ui` (a missing header, a print macro). Check whether `gadgets/gadget-sdk`, which gadgets link but core does not, should stay outside, and say so in the comment.

It can ride on the next change that touches the architecture test.

## Done when

`just test` runs the header and print rules over `gadgets/gadget-ui`, `gadgets/ui-kit` and `gadgets/gadget-ui-host`, and the doc comment of `GADGET_WORKSPACE_CRATES` states why each listed crate is there.

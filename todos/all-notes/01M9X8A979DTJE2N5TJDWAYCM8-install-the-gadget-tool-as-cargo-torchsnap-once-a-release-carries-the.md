---
title: "Install the gadget tool as cargo-torchsnap once a release carries the new name"
kind: docs
component: gadget-sdk
status: blocked
origin: implementation
tags: [tooling]
---
# Install the gadget tool as cargo-torchsnap once a release carries the new name

The gadget tool's package is `cargo-torchsnap` in `tools/cargo-torchsnap/` since 2026-12-15. Install commands still read `cargo install --git https://github.com/jakobwesthoff/torchsnap --tag v0.17.0 torchsnap-gadget-tool`, because every tag up to `v0.18.0-beta.2` carries the old package name and the new one would fail there.

## Places

- `tools/cargo-torchsnap/README.md`, the install step.
- `gadgets/com-example-template/README.md`, the install step.
- torchsnap-docs, `src/content/docs/development/packaging.mdx` and
  `your-first-gadget.mdx`, the install command, and
  `src/content/docs/style-reference.mdx`, which names the package without a tag.

`CHANGELOG.md` names the old package in the entry of its release and stays.

## Done when

The commands name `cargo-torchsnap` and the first tag that contains it, and `cargo install` with that command installs the `cargo-torchsnap` binary.

## Relations

- Blocked by: the first release tagged after the rename

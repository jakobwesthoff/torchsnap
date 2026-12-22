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
- torchsnap-docs, `src/content/docs/development/index.mdx`, the link to the
  template. It points at `gadgets/template` in the tag `v0.17.0`, which is
  right for that tag. From the first tag after the rename the directory is
  `gadgets/com-example-template`, so tag and path change together.

The template README tells readers to copy the template and build it outside the repository with the SDK and the tool of the tag `v0.17.0`. That fails until the release, for two reasons besides the package name (checked on 2026-12-22):

- The README calls `cargo torchsnap bundle`. The tool of `v0.17.0` and `v0.18.0-beta.2` has `pack` instead.
- `subscriptions` returns a `Vec<Sub>` on `main` and a single `Sub` in `v0.17.0`.

`CHANGELOG.md` names the old package in the entry of its release and stays.

## Done when

The commands name `cargo-torchsnap` and the first tag that contains it, and `cargo install` with that command installs the `cargo-torchsnap` binary.

The steps of the template README, followed with that tag in a copy outside the repository, end in a gadget that Torchsnap installs.

## Relations

- Blocked by: the first release tagged after the rename

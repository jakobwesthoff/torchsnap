---
title: "Install the gadget tool by its new package name cargo-torchsnap"
kind: bug
component: gadget-sdk
origin: implementation
tags: [tooling]
---
# Install the gadget tool by its new package name cargo-torchsnap

The documented command that installs the gadget tool fails. The tool's package is `cargo-torchsnap` in `tools/cargo-torchsnap/` since `d1d96004b` (2026-12-15), and `v0.18.0-beta.3` (2026-12-23) is the first tag with that name. The install commands moved to this tag but still name the old package:

```sh
cargo install --git https://github.com/jakobwesthoff/torchsnap --tag v0.18.0-beta.3 torchsnap-gadget-tool
```

That tag has no package `torchsnap-gadget-tool`. Read in the files of the tag on 2026-12-26; the command itself was not run.

## Places

In this repository, the package name in the install command:

- `tools/cargo-torchsnap/README.md`, line 38
- `gadgets/com-example-template/README.md`, line 29

In torchsnap-docs on `next`, under `src/content/docs/`:

- `development/your-first-gadget.mdx`, line 31, the install command
- `development/packaging.mdx`, line 80, the install command, and line 75, which names the crate in prose
- `style-reference.mdx`, line 106, an install command without a tag. It takes the default branch, which no longer has the old package, so it fails on the published site (`main`) as well.

The published docs on `main` otherwise name `torchsnap-gadget-tool` with the tag `v0.17.0`, which is right for that tag. `CHANGELOG.md` names the old package in the entry of its release and stays.

## Done when

- The commands name `cargo-torchsnap` with the tag `v0.18.0-beta.3` or a later one, and `cargo install` with that command installs the `cargo-torchsnap` binary.
- The steps of the template README, followed with that tag in a copy outside the repository, end in a gadget that Torchsnap installs. Nobody has tried them since the rename. The tag has the `bundle` subcommand the README calls.

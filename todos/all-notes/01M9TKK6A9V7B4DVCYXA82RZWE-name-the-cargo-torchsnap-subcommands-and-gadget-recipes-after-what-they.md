---
title: "Name the cargo torchsnap subcommands and gadget recipes after what they produce"
kind: improvement
component: gadget-sdk
status: needs-discussion
origin: discussion
tags: [tooling, api-design]
---
# Name the cargo torchsnap subcommands and gadget recipes after what they produce

`cargo torchsnap build` does more than build: it compiles the gadget, stamps its manifest and packs the `.torchsnap` archive. `just build-gadget` runs it, while `just package-gadget` only packs. A reader expects a "build" to build and a "package" to produce the archive, as `cargo build` and `cargo package` do. Jakob (2026-12-14) wants the names to follow what each command produces and to match the naming of the other recipes.

## Facts

- `cargo torchsnap build [<dir>]` (`tools/gadget-tool`): builds the crate for `wasm32-wasip2` in release mode, copies the component to the path `gadget.wasm` in `manifest.toml` names, writes the SDK's gadget API into the manifest, checks the manifest and packs `<dir>.torchsnap`.
- `cargo torchsnap pack [<dir>]`: checks the manifest and packs an already built component; runs no cargo. This is the path for a component built some other way.
- `just build-gadget <name>` runs `cargo torchsnap build gadgets/<name>`; `just build-gadgets` runs it for every gadget; `just package-gadget <name>` runs `cargo torchsnap pack`. `just stage-bundled-gadgets` calls `build-gadget` and stages the archives.
- A gadget directory without an archive loads as well: debug builds scan `gadgets/` and the user's gadget directory accepts directory-form gadgets (`crates/torchsnap-gadget-services/src/gadget_source/discovery.rs`). A build that stops before the archive is therefore useful during development.
- The app recipes name the steps by result: `bundle` builds and assembles the bundle, `tarball`, `appimage` and `dmg` pack it for distribution.
- Authors install the tool with `cargo install --git ... torchsnap-gadget-tool`. The docs site (`development/packaging.mdx`, `development/your-first-gadget.mdx`) and `docs/api/gadget-development.md` name `cargo torchsnap build` and `pack`, so a rename reaches authors.

## Proposal to discuss

- `cargo torchsnap build`: compile, copy the component and stamp the manifest. No archive.
- `cargo torchsnap package`: `build`, then check and pack `<dir>.torchsnap`. `--no-build` packs a component built some other way and takes over `pack`.
- The recipes follow: `build-gadget(s)` builds, `package-gadget(s)` produces the archives, and `stage-bundled-gadgets` packages.

## Open questions

- Whether `build` changes its meaning or gets a new name, given that authors run `cargo torchsnap build` today and would get no archive after the change.
- Whether `pack` stays as an alias for a release, and whether `build` prints a hint that the archive now comes from `package`.
- Whether the recipe names follow the app's pattern more closely (a `bundle-gadget`, by analogy with `bundle`).

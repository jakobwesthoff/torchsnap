# cargo-torchsnap

`cargo torchsnap`, the tool that builds a gadget directory and turns it
into a `.torchsnap` archive.

## How it works

`build` does three things in order for the gadget in a directory. It
builds the crate for `wasm32-wasip2` in release mode, then copies the
component to the path that `gadget.wasm` in `manifest.toml` names. It
writes the gadget API of the SDK the crate resolves into the manifest,
and refuses a manifest Torchsnap would refuse. The manifest is checked
before cargo runs and written only after the build succeeded, so a
refusal or a failed build leaves the directory as it was.

`bundle` does everything `build` does, then packs the directory into
`<dir>.torchsnap`. A refusal or a failed build writes no archive.

`bundle --no-build` packs an already built gadget. It checks the manifest
the same way, requires the component at the path the manifest names,
runs no cargo and changes no file.

The manifest rules come from `torchsnap-gadget-manifest`, the same crate
the host uses.

## Getting started

1. In this repository, `just build-gadget` and `just bundle-gadget` run
   the tool.

   ```sh
   just bundle-gadget app-torchsnap-calculator
   ```

2. Outside this repository, install it and run it in a gadget directory.

   ```sh
   cargo install --git https://github.com/jakobwesthoff/torchsnap --tag v0.18.0-beta.3 torchsnap-gadget-tool
   cargo torchsnap bundle
   ```

   The directory defaults to `.`. Install the tool from the tag of the
   Torchsnap release the gadget's SDK comes from.

## Where to look next

- `src/main.rs`: the two subcommands.
- `src/lib.rs`: `build`, `bundle` and `bundle_built`.
- `src/stamp.rs` and `src/inspect.rs`: writing and reading the gadget API.
- `src/pack.rs`: what goes into the archive.
- The docs site's [Packaging](https://docs.torchsnap.app/development/packaging/) page: how a gadget
  is built and distributed.

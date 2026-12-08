# torchsnap-gadget-tool

`cargo torchsnap`, the tool that turns a gadget directory into a
`.torchsnap` archive.

## How it works

`build` does four things in order for the gadget in a directory. It builds
the crate for `wasm32-wasip2` in release mode, then copies the component to
the path that `gadget.wasm` in `manifest.toml` names. It writes the gadget
API of the SDK the crate resolves into the manifest, and refuses a manifest
Torchsnap would refuse. Last it packs the directory into
`<dir>.torchsnap`. The manifest is checked before cargo runs and written
only after the build succeeded, so a refusal or a failed build leaves the
directory as it was.

`pack` packs an already built gadget. It checks the manifest the same way,
requires the component at the path the manifest names, runs no cargo and
changes no file.

The manifest rules come from `torchsnap-gadget-manifest`, the same crate
the host uses.

## Getting started

1. In this repository, `just build-gadget` runs the tool.

   ```sh
   just build-gadget calculator
   ```

2. Outside this repository, install it and run it in a gadget directory.

   ```sh
   cargo install --git https://github.com/jakobwesthoff/torchsnap --tag v0.17.0 torchsnap-gadget-tool
   cargo torchsnap build
   ```

   The directory defaults to `.`. Install the tool from the tag of the
   Torchsnap release the gadget's SDK comes from.

## Where to look next

- `src/main.rs`: the two subcommands.
- `src/lib.rs`: `build` and `package`.
- `src/stamp.rs` and `src/inspect.rs`: writing and reading the gadget API.
- `src/pack.rs`: what goes into the archive.
- `docs/api/gadget-development.md`: how a gadget is built and
  distributed.

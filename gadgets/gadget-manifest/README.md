# torchsnap-gadget-manifest

The rules of a gadget's `manifest.toml`: its schema and every check that
runs when one is read.

## How it works

The host (`torchsnap-core`) and the gadget SDK's test harness parse a
manifest with the same function, `Manifest::parse`. A gadget's own tests
therefore refuse the manifest the host refuses, with the host's text. The
tool `cargo torchsnap` reads manifests the same way.

`Manifest` holds a `GadgetMeta` (`[gadget]`) and the tables the host
knows: `settings`, shortcuts, permissions, storage, schedules and the
settings page. The submodules hold their checks: `permissions`, `storage`,
`schedules`, `page`, `paths` and `api`.

The crate is empty on WebAssembly, and its dependencies are for native
targets only. No gadget links it.

## Getting started

1. Parse a manifest. A refusal is a `ManifestError`.

   ```rust
   let manifest = Manifest::parse(&text)?;
   ```

2. Read what the gadget declared, such as `manifest.gadget`,
   `manifest.permissions` or `manifest.schedules`. A key the host does not
   know does not refuse the manifest. `unknown_key_warnings` lists it.

3. Add a rule where its table is: a permission check goes to
   `src/permissions/`, a schedule check to `src/schedules.rs`. Put the
   test next to it in the `_tests.rs` file.

## Where to look next

- `src/lib.rs`: `Manifest`, `GadgetMeta` and `GadgetId`.
- `src/error.rs`: the errors that word a refusal.
- `tools/gadget-tool/src/lib.rs`: a call site.
- `docs/api/gadget-development.md`, "Manifest (`manifest.toml`)": every
  table and key.

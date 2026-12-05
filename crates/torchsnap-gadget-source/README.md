# torchsnap-gadget-source

Where a gadget's files come from and how its paths and command arguments
are checked, without the WASM engine.

## How it works

A gadget loads from one of two backing stores. `DirectorySource` reads a
plain directory, which development uses to avoid zipping on every change.
`ArchiveSource` reads a `.torchsnap` zip archive, which production uses.
Both implement `GadgetSource`: the parsed manifest and the bytes of any file
of the gadget. The rest of the host does not care which one loaded a gadget.
`GadgetSourceKind` records where the gadget came from, so the UI can badge it
and decide whether it can be uninstalled. `source_registry` maps gadget ids to
their sources for the asset requests.

`discovery` lists the search roots and the gadget entries below them. The
system root holds the bundled gadgets, the dev root is the `gadgets/`
directory of the checkout in debug builds, and the user root is
`<app_data_dir>/gadgets/`. Within a root an archive shadows a directory with
the same stem.

`path_safety` answers "is this candidate path inside this root?". It
canonicalizes the deepest existing ancestor, so a symlink cannot lead out,
and it rejects a dangling link. `argv_matcher` is the security-critical core
of the `command` capability: it compiles the `[[permissions.command]]` rules
of a manifest and finds the single rule that accepts an observed binary and
argument list.

The `test-support` feature adds `test_helpers`: manifest TOML and
`.torchsnap` archive builders for the tests of crates that depend on this one.
Only dev-dependencies enable it.

## Getting started

1. Open an archive and read the manifest and a file.

   ```rust
   let source = ArchiveSource::open(path)?;
   ```

2. Build an archive for a test, with a manifest of your own.

   ```rust
   use torchsnap_gadget_source::test_helpers::archive_with_manifest;
   ```

3. Check a path a gadget names against its root before touching it, with
   `path_safety`.

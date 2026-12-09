# torchsnap-caps

The capabilities of a gadget: what it may open, fetch, read, run and store.
Each capability is a type that holds both its implementation and its
permission rules, so permission checking happens inside it and a caller never
pre-checks.

## How it works

`ProvisionedCaps` bundles the capabilities of one gadget instance. A field is
`Some` when the gadget asked for the capability and `None` when it did not,
and the accessors (`caps.http()`, `caps.opener()` and so on) panic with a clear
message on an absent one, since the host provisions every capability a
gadget requests.

The capabilities are `OpenerCap` (URLs and paths), `HttpCap`, `FilesystemCap`
(read-only), `CommandCap`, `ClipboardCap`, `SqlStorageCap`,
`WebsiteMetadataCap`, `IconCacheCap`, `SettingsCap`, `FrecencyCap` and
`PathResolverCap`. The permission tables come from the manifest: a
`CapRequest` carries the manifest crate's own `OpenerPermissionsDef`,
`HttpPermissionsDef`, `FsPermissionsDef` and `CommandPermissionDef` rules,
and the capability builds from them as they are. `SqlStorageConfig` is the
one request type of its own, since it holds the migration files' contents
where the manifest names their paths.

`FilesystemCap` expands the `${...}` substitution variables of its patterns,
compiles them into a glob set and matches the canonical path of a request, so
a symlink that leads out of the allowed locations is refused. With
`with_file_picker` the cap also lets a gadget ask the user for one file
(`start_pick`): the host's file panel opens through `HostServices::pick_file`,
the extension of the choice is checked, and the gadget gets a reader for
exactly that file. One panel per gadget stays marked as open until the user
answers it, whether or not the gadget still waits. `CommandCap`
matches the requested binary and argument list against the compiled rules of
the manifest (`torchsnap-gadget-source`'s `argv_matcher`), runs the process
with a minimal environment and enforces its timeout and output cap. The
blocking calls run inside `tokio::task::block_in_place`, so one gadget's call
does not stop the others.

Each capability's error has a `guest_message()`, the text a gadget reads.
The mapping of these errors to the WIT errors of a gadget lives in
`torchsnap-gadget-runtime`'s WASM host (`runtime/host/`).

The `test-support` feature adds `FilesystemCap::below_root`, which reads below
a test root, `CommandCap::with_search_path`, which gives the command cap a
search path of a test, and a few more constructors the host's tests use.
Only dev-dependencies enable it.

## Getting started

1. Build the capability from the manifest's rules and the paths of the gadget.

   ```rust
   let cap = FilesystemCap::new(&["${xdg-config}/*.dat".into()], &ctx)?;
   ```

2. Call it. A refusal comes back as the capability's own error.

   ```rust
   let bytes = cap.read_file(path, false)?;
   ```

3. Show a failure to the gadget with its guest message.

   ```rust
   let text = error.guest_message();
   ```

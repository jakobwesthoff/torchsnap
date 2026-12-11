# 17. Compile gadgets with Winch into a file-backed cache and instantiate them only while enabled

Date: 2026-04-11

## Status

Accepted

Amends [10. Give every gadget its own SQL database and file storage, confined to its own state directory](0010-give-every-gadget-its-own-sql-database-and-file-storage-confined-to-its-own-state-directory.md)

Amends [16. Give the gadget API its shape, schedule gadget work from the manifest and name the manifest ids and permissions](0016-give-the-gadget-api-its-shape-schedule-gadget-work-from-the-manifest-and-name-the-manifest-ids-and-permissions.md)

Amended by [24. Assemble, sign, notarize, package and publish releases locally as one Apple silicon DMG](0024-assemble-sign-notarize-package-and-publish-releases-locally-as-one-apple-silicon-dmg.md)

Amended by [73. Run helper work in helper processes of one generic kind and compile gadget components in one](0073-run-helper-work-in-helper-processes-of-one-generic-kind-and-compile-gadget-components-in-one.md)

Amended by [74. Compile gadgets with Cranelift](0074-compile-gadgets-with-cranelift.md)

Amended by [77. Put the log, the crash report, the settings and the compile cache in the platform's directories](0077-put-the-log-the-crash-report-the-settings-and-the-compile-cache-in-the-platform-s-directories.md)

## Context

With the built-in gadgets as WebAssembly, the idle resident memory of the host
process grew from about 45 MB to about 242 MB with 7 gadgets loaded (5.2 MB of
WASM). Switching wasmtime's Cranelift to its Winch compiler took the process
to about 110 MB. Compiled code that lives in anonymous heap memory cannot be
paged out. `Component::serialize` writes it to a file, and
`Component::deserialize_file` maps that file, so the system pages the code in
on use and takes it back under memory pressure. With the file-backed cache the
process idled at about 52 MB, within 4 MB of the figure before WASM.

A gadget that is installed but switched off should cost almost nothing. Its
instance holds a wasmtime `Store`, linear memory and a resource table, which
can be tens of megabytes of heap for a gadget with a large table.

Under the hardened runtime, which notarization requires, loading a mapped file
as executable code needs entitlements. The compile-cache files are written at
runtime and are not code signed. A test on Apple Silicon with wasmtime 49 and
Winch showed that a hardened-runtime build without them fails to load the
mapping (`Permission denied`), and that the allowance of unsigned executable
memory alone does not suffice for `deserialize_file`. With only
`disable-library-validation` the app was killed at startup.

## Decision

**Winch is the compiler.** The engine sets `Strategy::Winch` explicitly
(`torchsnap-gadget-runtime`, `runtime/engine.rs`).

**Each gadget has a `CachedComponent`.** On the first `acquire()` it compiles
the gadget's WASM bytes, serializes the component to disk, drops the
heap-allocated compiled image and loads the component again with
`deserialize_file`, so it is file-backed. Later launches deserialize the
cached file and skip compilation. `release()` drops the in-memory component
and keeps the file. The cache file is
`gadget-home/<gadget-id>/compile-cache/<blake3>.<engine_hash>.cwasm`, named by
the BLAKE3 hash of the WASM bytes and the engine's
`precompile_compatibility_hash`, so a changed component or engine
configuration misses the cache. Stale `.cwasm` files are pruned when a
component is acquired, and a file that fails to load is rewritten from a
fresh compile.

**The bridge owns the lifecycle.** `WasmRuntime` is a stateless compile and
instantiate service. The gadget's bridge creates a fresh instance from the
cached component when the gadget is enabled, and the first acquire of the
component compiles it or loads its cache file, so a component that cannot be
compiled fails the gadget's enable. Disabling drops the instance, and the
wasmtime `Store` is freed. A disabled gadget holds at most its cached
component. Re-enabling runs the guest's `enable()` on fresh state, so state
that has to outlive a disable lives in the gadget's SQL storage (ADR 10).

**The app is entitled to map the cache.** `packaging/macos/Entitlements.plist`
grants `com.apple.security.cs.disable-library-validation` and
`com.apple.security.cs.allow-unsigned-executable-memory`, and the host keeps
loading gadgets with `deserialize_file`. Loading the cache from bytes with
`Component::deserialize` and only the second entitlement was rejected: it
gives up the file-backed mapping.

## Consequences

- Gadgets run in hardened-runtime builds and keep the file-backed cache.
- `disable-library-validation` also lets the process load native code that is
  not signed by Apple or by the same team.
- Winch produces slower native code than Cranelift.
- A hardened-runtime build without both entitlements keeps running but loads
  no gadget: the cache logs "corrupt compile cache, recompiling" and the
  second load fails too.
- Only Apple Silicon was tested.

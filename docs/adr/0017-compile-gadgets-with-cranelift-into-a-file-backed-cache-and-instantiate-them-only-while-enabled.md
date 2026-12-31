# 17. Compile gadgets with Cranelift into a file-backed cache and instantiate them only while enabled

Date: 2026-04-11

## Status

Accepted

Amends [10. Give every gadget its own SQL database and file storage, confined to its own state directory](0010-give-every-gadget-its-own-sql-database-and-file-storage-confined-to-its-own-state-directory.md)

Amends [16. Give the gadget API its shape and name the manifest ids and permissions](0016-give-the-gadget-api-its-shape-and-name-the-manifest-ids-and-permissions.md)

Amended by [24. Assemble, sign, notarize and package the macOS release as one Apple silicon DMG and publish releases locally](0024-assemble-sign-notarize-and-package-the-macos-release-as-one-apple-silicon-dmg-and-publish-releases-locally.md): the two entitlements are part of the signed bundle, and `tools/verify-bundle` checks them.

Amended by [63. Run helper work in helper processes of one generic kind and compile gadget components in one](0063-run-helper-work-in-helper-processes-of-one-generic-kind-and-compile-gadget-components-in-one.md): a helper process compiles the gadgets, and the app never compiles by itself.

Amended by [64. Put the log, the crash report, the settings and the compile cache in the platform's directories](0064-put-the-log-the-crash-report-the-settings-and-the-compile-cache-in-the-platform-s-directories.md): the compiled files lie in the app's cache directory, not in `gadget-home/<id>/`.

Amended by [113. Load the compile cache without checking who wrote it](0113-load-the-compile-cache-without-checking-who-wrote-it.md): the app loads the compile cache without checking who wrote it.

## Context

Compiled code that lives in anonymous heap memory cannot be paged out.
`Component::serialize` writes it to a file, and
`Component::deserialize_file` maps that file, so the system pages the code in
on use and takes it back under memory pressure. With the built-in gadgets as
WebAssembly and the file-backed cache, the process idled at about 52 MB,
within 4 MB of the figure before WASM.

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

wasmtime offers two compilers, Cranelift and Winch. Measured on 2026-12-08
with all bundled gadgets, without the app (the core headless and the view
bench), five runs each, Winch against Cranelift:

| | Winch | Cranelift |
| --- | --- | --- |
| Mac, warm idle `phys_footprint` | 22.0 MB | 21.8 MB |
| Mac, cold start peak | 114 MB | 201 MB |
| Mac, cold idle afterwards | 75 MB | 86 MB |
| Mac, compile of all gadgets | 0.23 s | 1.05 s |
| Mac, emoji view call for `:k` | 4.5 ms | 3.0 ms |
| Mac, all `.cwasm` files | 26 MB | 16 MB |
| Linux, warm idle resident memory | 61 MB | 59 MB |
| Linux, cold resident memory | 198 MB | 224 MB |
| Linux, compile of all gadgets | 0.5 s | 2.8 s |

On Linux the `:k` call was 1.27 times faster with Cranelift; back to back
on the Mac, 2.1 to 2.4 times. The compile runs in the compile helper, which
ends after each compile (ADR 63), so the compiler's peak is the helper's,
not the app's.

## Decision

**Cranelift is the compiler.** `engine_config()` in
`torchsnap-helper-compile`, the configuration of the app and the compile
helper, sets `Strategy::Cranelift`, and both crates build wasmtime with
its `cranelift` feature and without `winch`. The configuration still
turns on the wide-arithmetic proposal, which the 0.16.0 release promised
to gadgets.

**Each gadget has a `CachedComponent`.** On the first `acquire()` it maps
the gadget's cache file, or has the compile helper compile the gadget's WASM
into that file and then maps it with `deserialize_file` (ADR 63), so the
component is file-backed. Later launches map the cached file and skip
compilation. `release()` drops the in-memory component and keeps the file.
The cache file lies in `<app cache dir>/compile-cache/<gadget-id>/`
(ADR 64) and is named by the BLAKE3 hash of the WASM bytes and the engine's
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
- A hardened-runtime build without both entitlements keeps running but loads
  no gadget: the cache logs "corrupt compile cache, recompiling" and the
  second load fails too.
- The entitlements were tested on Apple Silicon only.
- The engine hash changed with the move from Winch, so every cached `.cwasm`
  of a Winch build misses the cache and its gadget compiles once more.
- wasmtime's default proposals for Cranelift are those of Wasm 3.0 and
  wide arithmetic; for Winch they were those of Wasm 2.0.
- Each compile takes longer and needs more memory, in the compile helper.
- The app binary grew by 0.9 MB on Linux (x86_64, release), 0.06 MB with
  `gzip -9`.
- Measured on 2026-12-09 with the compile helper, which streams the WASM to
  the helper and the compiled component into the cache file, and six
  bundled gadgets (calculator, emoji-picker, bangs, open-url, awake,
  dictionary). On the Mac the core headless, five runs; on Linux the app,
  three runs; medians:

  | | Winch in the app (2026-12-08) | Cranelift in the helper |
  | --- | --- | --- |
  | Mac, cold start peak `phys_footprint` | 114 MB | 24.8 MB |
  | Mac, cold idle, from 10 to 90 s | 75 MB | 24.5 MB |
  | Mac, warm idle | 22.0 MB | 10.5 MB |
  | Mac, until all `.cwasm` files exist | 0.23 s | 1.28 s |
  | Mac, user CPU of the cold start | 0.74 s | 3.07 s |
  | Linux, cold peak resident memory (`VmHWM`) | 202 MB | 76 MB |
  | Linux, cold idle resident memory | 198 MB | 76 MB |
  | Linux, warm idle resident memory | 61 MB | 61 MB |

- At most four compile helpers run at once. The largest one reached
  100 MB resident on the Mac and 72 MB on Linux, all of them together
  168 MB and 134 MB. No helper process is left once the gadgets are
  enabled.

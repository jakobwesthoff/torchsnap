# 63. Run helper work in helper processes of one generic kind and compile gadget components in one

Date: 2026-12-09

## Status

Accepted

Amends [17. Compile gadgets with Cranelift into a file-backed cache and instantiate them only while enabled](0017-compile-gadgets-with-cranelift-into-a-file-backed-cache-and-instantiate-them-only-while-enabled.md)

Amends [24. Assemble, sign, notarize and package the macOS release as one Apple silicon DMG and publish releases locally](0024-assemble-sign-notarize-and-package-the-macos-release-as-one-apple-silicon-dmg-and-publish-releases-locally.md)

## Context

A cold start, the first launch and the first after an update, compiles
every gadget whose compiled file is missing. Under ADR 17 the compile ran
in the app, and the compiler's heap stayed in the process until it ended.
Measured on 2026-12-08 with all bundled gadgets: on the Mac the app's
`phys_footprint` stayed about 53 MB (Winch) or 64 MB (Cranelift) above
the warm idle of about 22 MB; on Linux the resident memory stayed near
200 MB against 60 MB warm. Cranelift's cold peak was 201 MB on the Mac,
against 114 MB with Winch.

Running SQL for the gadgets is the next piece of work meant for a process
of its own.

## Decision

**Helper work runs in helper processes of one generic kind.** The generic
part is `torchsnap_base::helper`. A kind implements `Helper`: its `NAME`,
a `PROTOCOL` number, an `Identity` that app and helper must share, and its
request and answer types. Each kind is an executable of its own,
`torchsnap-helper-<NAME>`, which the app finds next to its own executable.

- The app starts a helper with an empty environment and `/` as its working
  directory, and talks to it over its standard input and output in
  length-prefixed postcard frames.
- After the `Hello`, each request and each answer carries a payload of
  raw bytes after its frame, with its length in front. Both sides stream
  payloads from a reader of known length. The app writes an answer's
  payload into a writer as it arrives, so it never holds a payload in its
  heap; a helper may read and hold its payloads as it likes. A payload that
  ends early or runs past its limit ends the call.
- The helper's first frame is `Hello` with its protocol and identity. A
  helper that does not answer within 10 seconds, or answers with another
  protocol or identity, has not started.
- The app keeps the last 16 KiB of the helper's standard error for its
  log.
- A request has a time limit; a helper that exceeds it is killed. A crash,
  a kill or a broken frame ends the call with the helper's exit status.

**Gadget components compile in the compile helper.** The kind is
`Compile` in the crate `torchsnap-helper-compile`, which also holds
`engine_config()`, the one wasmtime configuration of the app and the
helper. Its identity is the engine hash, the hash of the engine's
`precompile_compatibility_hash` that ADR 17 puts into the cache file's
name. The WASM bytes are the request's payload, and the compiled
component is the answer's.

- The app hashes the gadget source's WASM for the cache name as a stream.
  On a miss it reads the source a second time and streams it to the
  helper.
- The app streams the compiled component into a temporary file in the
  cache directory, renames it to the cache name and maps it with
  `deserialize_file` as before. The helper holds the WASM and the
  compiled component in its heap and opens no files.

- One helper process per compile, which the app ends after its answer.
  At most `min(available cores, 4)` compile at once.
- A compile has 120 seconds (`GuestLimits::compile`).
- The app never compiles in its own process. A compile helper that is
  missing or does not start is a broken installation: the gadget's start
  fails with "Torchsnap could not start its compiler process. The
  installation is incomplete; please reinstall."
- A compile that fails, crashes or runs out of time fails the gadget's
  start with the reason.

The app keeps both entitlements of ADR 17, as it still maps the compiled
files. The compile helper maps no compiled code and has no entitlements.

**The bundle carries the helpers.** `packaging/helpers.toml` lists each
helper's name, cargo package and code signing identifier, and
`tools/list-helpers` reads it for the tools below.

- `just start`, `just bundle`, `just bundle-smoke` and the update
  rehearsal build the app and the helpers in one cargo call, as the engine
  hash covers wasmtime's cargo features and cargo unifies features only
  within one call.
- `tools/bundle-app` copies each helper into `Contents/MacOS` and fails
  without one.
- `just signed-bundle` signs each helper before the bundle, with its
  identifier, the hardened runtime and no entitlements, and then the
  bundle as ADR 24 decides.
- `tools/verify-bundle` checks that `Contents/MacOS` holds the app and
  exactly the listed helpers, each arm64 with the minimum macOS; with
  `--signed`, each helper's identifier, hardened runtime and missing
  entitlements. With `--check-helpers` it runs the app's hidden
  `--check-helpers` mode, which compiles a 142-byte component in the
  compile helper, maps the result from a file and calls it.
- `just bundle`, `just bundle-smoke`, `just signed-bundle` and
  `release-build` run that check; `release-build` runs it, through
  `tools/check-notarized`, on the bundle, the update archive and the DMG.

## Consequences

- The compiler's heap ends with the helper process after each compile.
- The compile helper links wasmtime and the compiler a second time. Its
  release build is 13.9 MB on disk on the Mac (arm64) and 4.0 MB with
  `gzip -9`; on Linux (x86_64) 19.0 MB and 5.0 MB (2026-12-09).
- A debug run of the app compiles gadgets only when the compile helper was
  built with it in one cargo call; `just start` does that.

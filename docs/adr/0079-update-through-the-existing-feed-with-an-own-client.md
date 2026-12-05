# 79. Update through the existing feed with an own client

Date: 2026-11-15

## Status

Proposed

Amends [53. Deliver updates through a signed feed on torchsnap.app](0053-deliver-updates-through-a-signed-feed-on-torchsnap-app.md)

## Context

ADR 0053 has Torchsnap update itself through `tauri-plugin-updater`.
The GPUI app has no Tauri runtime, and the plugin needs one.

Installed 0.16.x apps keep checking
`https://torchsnap.app/updates/latest.json` with the plugin
(2.14.1). They accept a release when:

- the feed's `version` is a semver greater than theirs and
  `platforms.darwin-aarch64` names the archive and its signature;
- the archive's minisign signature verifies against the public key
  with id `98AE138837DF1AC`, and its trusted comment carries
  `version:<feed version>` (`requireSignedVersion`);
- every entry of the `.tar.gz` sits under one top directory, since the
  plugin drops the first path component of each entry.

The plugin verifies with `minisign-verify`, accepting the prehashed and
the legacy algorithm. It unpacks the archive without path checks of its
own.

## Decision

The GPUI app updates itself with its own client in
`torchsnap-core/src/updates/`, reading the same feed, trusting the same
key and installing the same `Torchsnap.app.tar.gz`. Feed format, key
and archive layout stay as ADR 0053 describes them.

The update state machine drives an `UpdateBackend` trait (`check`,
`install`, `relaunch`). `FeedBackend` is the only backend. The state
machine and the update window know the trait's types (`Offer`,
`CheckOutcome`, `Progress`, the errors), never the engine.

Replacing the running `.app` and starting it again sit behind the
`BundleSwap` trait in core:

- `locate()` returns the path of the bundle that holds the running
  executable, nothing else. Which locations can replace themselves (not
  inside an `.app`, a mounted disk image, App Translocation) is decided
  in core.
- `staging_root(bundle)` names a directory on the bundle's volume.
- `verify_staged(staged)` checks the staged bundle's code signature.
- `install(staged, bundle)` and `relaunch(bundle)` take the path that
  `locate()` returned, so the location rules and the swap act on the
  same path.

The app implements `BundleSwap` over the platform crate and hands it to
the engine as `Arc<dyn BundleSwap>`.

The public key is `packaging/updater/pubkey.txt`, compiled into the
engine with `include_str!`; no other source of the key exists in a
release. While `src-tauri/tauri.conf.json` exists, a tool test keeps its
`plugins.updater.pubkey` byte-identical to the file.

The engine checks, in this order, and stops at the first failure:

1. Feed and archive URLs are https, also when `TORCHSNAP_UPDATE_FEED`
   replaces the feed URL.
2. The feed parses as the plugin parses it: `version` (alias `name`,
   leading `v` dropped) is semver, `pub_date` is RFC 3339 when present,
   the static `platforms` form or the dynamic top-level `url` and
   `signature`. A feed that is not newer is no update, even without a
   platform entry. A newer feed without a `darwin-<arch>-app` or
   `darwin-<arch>` entry is an error.
3. `min_macos`, when present, is a dotted number (missing parts count
   as 0); anything else is a feed error. A newer release whose
   `min_macos` is above the running macOS is reported as `Unsupported`
   and never offered.
4. The archive download stops at 512 MiB.
5. Signature verification as the plugin does it: base64-decode key and
   signature, `minisign-verify` with the legacy algorithm allowed, then
   the trusted comment's `version:` must equal the feed version.
6. Extraction into a staging directory the engine creates inside
   `staging_root`. Only regular files and directories pass; any other
   entry type, a `..`, absolute or prefix component, and any first
   component other than the archive's single `*.app` directory fail the
   update. File modes are masked to `0o777`; the staged bundle root is
   `0755`. The staged `Info.plist` names the signed version in
   `CFBundleShortVersionString` and an existing executable in
   `CFBundleExecutable`. On any failure the staging directory is
   removed.
7. `verify_staged` runs before anything installed is touched.

The HTTP client is core's `reqwest` (rustls, platform certificate
verifier), driven to completion on core's runtime, with transparent
decompression off so the body is the signed bytes. The new core
dependencies are `minisign-verify`, `flate2` and `tar`.

This amends ADR 0053 where it names `tauri-plugin-updater` as the
client. The feed, the key, the archive and the release steps of ADR
0053 stay.

## Consequences

- Archives the plugin accepts but that hold symlinks, hard links or
  more than one top directory fail in the GPUI client.
- A build without the `test-update-trust` feature (ADR 0089) cannot
  trust another key at run time.

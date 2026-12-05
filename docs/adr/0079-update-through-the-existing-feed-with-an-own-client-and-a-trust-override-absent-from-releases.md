# 79. Update through the existing feed with an own client and a trust override absent from releases

Date: 2026-11-15

## Status

Accepted

Amends [53. Deliver updates through a signed feed on torchsnap.app](0053-deliver-updates-through-a-signed-feed-on-torchsnap-app.md)

Amended by [111. Install an update only by the atomic swap and offer the download otherwise](0111-install-an-update-only-by-the-atomic-swap-and-offer-the-download-otherwise.md)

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
`crates/torchsnap-updates/`, reading the same feed, trusting the same
key and installing the same `Torchsnap.app.tar.gz`. Feed format, key
and archive layout stay as ADR 0053 describes them.

The update state machine drives an `UpdateBackend` trait (`check`,
`install`, `relaunch`). `FeedBackend` is the only backend. The state
machine and the update window know the trait's types (`Offer`,
`CheckOutcome`, `Progress`, the errors), never the engine.

Replacing the running `.app` and starting it again sit behind the
`BundleSwap` trait of `torchsnap-updates`:

- `locate()` returns the path of the bundle that holds the running
  executable, nothing else. Which locations can replace themselves (not
  inside an `.app`, a mounted disk image, App Translocation) is decided
  in `torchsnap-updates`.
- `staging_root(bundle)` names a directory on the bundle's volume.
- `volume_is_read_only(bundle)` says whether the volume that holds the
  bundle is mounted read-only. It is asked only for a bundle under
  `/Volumes`, so an app on a second drive, which is mounted under
  `/Volumes` too, updates itself. A volume that cannot be read counts as
  writable and logs a warning. The window then offers the install, which
  downloads and verifies the archive and, if the volume is read-only
  after all, ends with "Torchsnap could not prepare the update" naming
  the folder it tried to stage in and the OS error.
- `volume_is_disk_image(bundle)` says whether that volume is a mounted
  disk image. It is asked only for a bundle on a read-only volume under
  `/Volumes` and words the refusal of the update: a disk image or a
  read-only volume. A writable disk image is not recognised. A volume
  that cannot be told from a disk image counts as none.
- `verify_staged(staged, policy)` checks the staged bundle's code
  signature. With `SignaturePolicy::MatchRunningApp` the signature must
  satisfy the running app's designated requirement, so an update comes
  from the same signing team as the installed app; an ad-hoc signed
  update never does. `SignaturePolicy::AnyValid` accepts any valid
  signature, ad hoc included, and only builds with `test-update-trust`
  pass it.
- `install(staged, bundle, version, policy)` and `relaunch(bundle)`
  take the path that `locate()` returned, so the location rules and the
  swap act on the same path.

The app implements `BundleSwap` over the platform crate and hands it to
the engine as `Arc<dyn BundleSwap>`.

The public key is `packaging/updater/pubkey.txt`, compiled into the
engine with `include_str!`; no other source of the key exists in a
release. 
The engine checks, in this order, and stops at the first failure:

1. Feed and archive URLs are https, also when `TORCHSNAP_UPDATE_FEED`
   replaces the feed URL, except `http://127.0.0.1` in a build with the
   `test-update-trust` feature. The downloader applies the same rule to
   the first request and to every redirect, so other http hosts stay
   refused as the target of a redirect too.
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
4. The archive download stops at 512 MiB. A download that, after two
   minutes, averages less than 4 KiB per second fails.
5. Signature verification as the plugin does it: base64-decode key and
   signature, `minisign-verify` with the legacy algorithm allowed, then
   the trusted comment's `version:` must equal the feed version.
6. Extraction into a staging directory the engine creates inside
   `staging_root`. Only regular files and directories pass; any other
   entry type, a `..`, absolute or prefix component, and any first
   component other than the archive's single `*.app` directory fail the
   update. File modes are masked to `0o755`; the staged bundle root is
   `0755`. The unpacked files are capped at 2 GiB, the decompressed
   stream at 2.5 GiB, the archive at 100,000 entries and each entry path
   at 1024 bytes. The staged `Info.plist` names the signed version in
   `CFBundleShortVersionString` and an existing executable in
   `CFBundleExecutable`. On any failure the staging directory is
   removed.
7. `verify_staged` runs before anything installed is touched, with
   `MatchRunningApp` unless the build has `test-update-trust`.

Rehearsing an update end to end on a developer Mac needs a throwaway key
and a feed served over plain http on the same machine. A release must not
honour a key from the environment or an http feed. `torchsnap-updates`
therefore has a Cargo feature `test-update-trust`, off by default and
never enabled by a release recipe. With the feature:

- the engine reads `TORCHSNAP_UPDATE_PUBKEY` (base64 of a minisign public
  key file) and trusts that key in place of the release key;
- feed and archive URLs may be `http://127.0.0.1`;
- the staged bundle passes with any valid code signature, ad hoc
  included, since the rehearsal's builds are signed ad hoc.

Without the feature, the engine trusts only the embedded release key and
only https URLs, and the name `TORCHSNAP_UPDATE_PUBKEY` is not compiled
into the binary. `tools/verify-bundle --check-paths`, which `just bundle`
runs on every assembled release bundle, fails when the string is in the
binary. The guard checks the binary instead of refusing the feature in
release-profile builds, so the rehearsal can build the feature with the
release profile.

The macOS install swaps the staged bundle in with `renamex_np`, or two
renames where the file system cannot swap. When the user may not write
the app's folder, a command runs as root after the administrator prompt.
It never moves or deletes anything in the user's staging directory,
which any process of the user can change while the prompt is open:

- it removes work directories that killed runs left next to the app,
  if root owns them with mode `0700` and they are no symlinks;
- it requires the staged bundle to be a directory and no symlink, and
  copies it with `ditto`, without ACLs, extended attributes and resource
  forks, into a new directory next to the app that root owns with mode
  `0700`;
- it clears the copy's BSD file flags, gives it the owner and group of
  the installed app and drops group and world write and the setuid and
  setgid bits;
- it verifies the copy with `codesign --verify --deep --strict`, against
  the running app's designated requirement unless the policy is
  `AnyValid`, and requires the copy's `CFBundleShortVersionString` to be
  the signed version, which `install` receives from the engine;
- it swaps the copy in, and removes the previous app and the work
  directory as a best effort that does not fail an install already in
  place. The moves of the fallback use `mv -h`, so a symlink at the
  target is never followed.

If the moves can neither finish nor be undone, the previous app goes to
`<Name> (previous version).app` next to the app, or stays in the work
directory, which the error names.

After a failed install the engine keeps its staging directory when the
swap names a kept backup in it, when the app is missing from its place,
or when `<staged>.previous` exists.

The HTTP client is `reqwest` with rustls, driven to completion on core's
runtime, with transparent decompression off so the body is the signed
bytes. `torchsnap-updates` depends on `minisign-verify`, `flate2` and
`tar` for the verification and the extraction.

This amends ADR 0053 where it names `tauri-plugin-updater` as the
client. The feed, the key, the archive and the release steps of ADR
0053 stay.

## Consequences

- Archives the plugin accepts but that hold symlinks, hard links or
  more than one top directory fail in the GPUI client.
- A build without the `test-update-trust` feature cannot trust another
  key at run time.
- A build with the feature trusts any key named in its environment.

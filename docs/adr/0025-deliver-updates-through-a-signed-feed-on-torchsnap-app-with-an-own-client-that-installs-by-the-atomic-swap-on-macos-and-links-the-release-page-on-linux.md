# 25. Deliver updates through a signed feed on torchsnap.app, with an own client that installs by the atomic swap on macOS and links the release page on Linux

Date: 2026-09-24

## Status

Accepted

Amends [24. Assemble, sign, notarize and package the macOS release as one Apple silicon DMG and publish releases locally](0024-assemble-sign-notarize-and-package-the-macos-release-as-one-apple-silicon-dmg-and-publish-releases-locally.md)

Amended by [70. Release Linux as an AppImage and a tarball built in a Debian 12 container and published with the Mac release](0070-release-linux-as-an-appimage-and-a-tarball-built-in-a-debian-12-container-and-published-with-the-mac-release.md): the feed has a signed `linux-x86_64` entry for the AppImage.

Amended by [79. Release the Linux files for aarch64 next to x86_64](0079-release-the-linux-files-for-aarch64-next-to-x86-64.md): the feed also has an entry `linux-aarch64`.

Amended by [97. Ship the app's commands as a gadget that asks for each one](0097-ship-the-app-s-commands-as-a-gadget-that-asks-for-each-one.md): the Check for Updates entry comes from a WASM gadget that calls `check-for-updates`, and `HostEffect` is gone.

Amended by [141. Offer every update for download in the browser, from an address built in one place](0141-offer-every-update-for-download-in-the-browser-from-an-address-built-in-one-place.md): the window offers the download beside the install and after a failed one, the address is the release file of the running install for the offered version, on both systems, and the architecture of `UpdateTarget` is an enum.

## Context

Torchsnap updates itself from a feed that torchsnap.app serves. The Tauri build
read it with `tauri-plugin-updater`, which needs a Tauri runtime, and the GPUI
app has none. Installed 0.16.x apps keep checking the same feed with the
plugin (2.14.1), and an update must stay acceptable to them. They accept a
release when:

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

### The feed and the release files

The feed of a release is the file `release.json`:

- `version`, `pub_date` (RFC 3339) and `notes` (the release's CHANGELOG
  section);
- `platforms.darwin-aarch64` with `url` pointing at `Torchsnap.app.tar.gz` of
  exactly that release (`releases/download/v<version>/...`, not
  `latest/download`) and `signature` (the content of the `.sig`);
- `platforms.linux-x86_64`: the AppImage of the version and its minisign
  signature with the update key. Writing that entry belongs to the Linux
  release work (ADR 70), not to the client;
- `releases`: version, date and notes of every CHANGELOG section that is not a
  pre-release;
- the commit, the DMG's SHA-256 and the top-level `min_macos` (ADR 24).

`release-publish` uploads `Torchsnap.dmg`, `Torchsnap.app.tar.gz`,
`Torchsnap.app.tar.gz.sig`, the Linux files of ADR 70 and `release.json`,
and then starts the
torchsnap-web deploy. torchsnap-web downloads `release.json` of the latest
release from GitHub and serves it as `/updates/latest.json`, and its build fails
when the download fails. Pre-releases are never offered.

The archive is signed with the updater key: the private key lives at
`TORCHSNAP_UPDATER_KEY_PATH` (outside the repository, kept in the maintainer's
password manager) and its public key is `packaging/updater/pubkey.txt`. Only a
holder of the private key can produce an archive the installed apps accept.
Losing the key or its password means installed apps cannot verify any further
update and have to be reinstalled by hand from a DMG built with a new key.
`TORCHSNAP_UPDATE_FEED` replaces the feed URL in every build, for testing
against another feed. Sparkle through a third-party Tauri plugin was rejected.

### The client

The GPUI app updates itself with its own client in
`crates/torchsnap-updates/`, reading the same feed, trusting the same
key and installing the same `Torchsnap.app.tar.gz`. Feed format, key
and archive layout stay as above. macOS and Linux release every version
for both systems.

`UpdateTarget` in `torchsnap-updates` says what the client differs in per
system, built once by `UpdateTarget::current()`: `Mac { arch }` on macOS
and `Linux { arch }` on every other system, with `arch` from
`std::env::consts::ARCH`. The feed, the engine and the state machine ask
it instead of testing the system themselves. `FeedBackend` holds it in
place of the architecture.

- `Mac` reads the keys `darwin-<arch>-app` and `darwin-<arch>`, checks
  `min_macos`, treats a newer feed without such an entry as an error and
  links the latest DMG for download. `check_context` reads the macOS
  version only for this target.
- `Linux` reads the key `linux-<arch>` and ignores `min_macos`. A feed
  without a `linux-<arch>` entry, which a macOS-only release is, is
  `Decision::UpToDate` on Linux, not an error. A dynamic feed serves one
  entry for every key.

`Offer` carries `download_url`, which the backend takes from
`UpdateTarget::download_url`, and the state machine copies it into the
available state. On macOS it is the latest DMG,
`https://github.com/jakobwesthoff/torchsnap/releases/latest/download/Torchsnap.dmg`.
On Linux it is the release page of the offered version,
`https://github.com/jakobwesthoff/torchsnap/releases/tag/v<version>`.

The launcher lists "Check for Updates" next to "Settings" and "Quit
Torchsnap", on every system. `Command::CheckForUpdates` of the built-in
commands gadget has the subtitle "Look for a new version of Torchsnap",
the icon `arrow-path`, the keywords `update`, `upgrade` and `new version`,
and the primary action "Check". It returns `HostEffect::CheckForUpdates`,
which the host hands to `ShellServices::check_for_updates`. The app's
adapter posts `crate::app::update::check_for_updates`, the function the tray
item calls, to the main thread.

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
   platform entry. The platform entry is read as `UpdateTarget` says.
3. For the `Mac` target, `min_macos`, when present, is a dotted number (missing parts count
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

On Linux the client installs nothing. For a target that installs
nothing, `FeedBackend::check` sets `LocationProblem::NoInstaller` without
asking the bundle swap. The update window offers Download for any
location problem. The sentence of `NoInstaller` is "The Linux version of
Torchsnap can't update itself yet. Download the new version from its
release page and install it the way you installed this one."

On macOS the swap is the only install. `BundleInstaller::install` and
`BundleSwap::install` take the staged and the installed bundle and exchange
them with `renamex_np(RENAME_SWAP)`. A failed swap leaves the installed app as
it was, so no error names a kept backup and the engine always deletes its
staging directory. A two-rename fallback with backups, an install as root
through an administrator prompt (which would build a shell command out of
paths and a code requirement) and the prompt itself do not exist. Every
supported Mac (12.0 and later) boots from APFS, which supports the swap, and
`/Applications` is writable by the admin group.

Two more location problems are judged before the download:
`LocationProblem::NotWritable` says the user may not change the app's folder or
the bundle, and `LocationProblem::NoAtomicSwap` says the volume cannot swap.
`BundleInstaller` and `BundleSwap` answer them through `bundle_is_writable` and
`volume_can_swap`. The update window words them like the other problems, ends
each sentence in the download offer and shows the download button. A swap that
fails with `ENOTSUP` is `PlatformError::CannotSwap`, and one that fails with
`EACCES`, `EPERM` or `EROFS` is `PlatformError::NotWritable`. The adapter turns
them into `SwapError::Location`, and the engine into `InstallError::Location`.
A probe that fails counts as a pass: the install then runs and fails with its
own error if the app cannot be replaced after all.

The HTTP client is `reqwest` with rustls, driven to completion on core's
runtime, with transparent decompression off so the body is the signed
bytes. `torchsnap-updates` depends on `minisign-verify`, `flate2` and
`tar` for the verification and the extraction.

## Consequences

- Archives the plugin accepts but that hold symlinks, hard links or
  more than one top directory fail in the GPUI client.
- A build without the `test-update-trust` feature cannot trust another
  key at run time.
- A build with the feature trusts any key named in its environment.
- An update into a folder the user cannot write, such as an app another user
  installed, and an update on a volume without `RENAME_SWAP` offer the
  download. The user replaces the app in Finder, which asks for the
  administrator password itself.
- Every update check sends a request to torchsnap.app, which GitHub Pages
  serves and which sees the IP address. A release is offered to installed apps
  only after the torchsnap-web deploy has run.

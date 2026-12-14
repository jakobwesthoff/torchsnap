# Signing and releasing Torchsnap

How a build of Torchsnap is signed, notarized and published as a
release. The day-to-day work on the code is in the
[README](../README.md) and in [development.md](development.md).

## Signing macOS builds

`just bundle` leaves `target/bundle/Torchsnap.app` unsigned. Signing is
a separate step, so a local build stays attachable for lldb (ADR 0024),
which cannot attach to a signed bundle. Instruments' Allocations needs a
copy signed with `get-task-allow`; [Profiling with
Instruments](development.md#profiling-with-instruments) has the
commands.

The signing recipes build on each other, so each one builds and does
what the ones before it do. `just signed-bundle` builds the bundle and
signs it with the hardened runtime and the entitlements in
`packaging/macos/Entitlements.plist`, which gadget code needs to run
under the hardened runtime (ADR 0017). It signs with
`APPLE_SIGNING_IDENTITY`, or ad-hoc (`-`) when that is not set, and
checks the result with `tools/verify-bundle --signed --check-helpers`.
`just notarized-bundle` then notarizes the app and staples the ticket.
`just dmg` builds the styled DMG from the bundle with `tools/build-dmg`.
The tool runs dmgbuild through uv, with the versions pinned in the
script, and neither signs nor notarizes. The window layout is
`packaging/macos/dmg-settings.py` and the background picture is
`assets/dmg-background/dmg-background.tiff`.

`just signed-dmg` builds a DMG to hand out from the working tree, on any
branch: it builds the bundle, signs and notarizes it, builds the DMG
from it, signs and notarizes the DMG and checks with
`tools/check-notarized` that Gatekeeper accepts the DMG and the app in
it. It needs a Developer ID and fails before the build starts without
one. The credentials come from the release file
(`~/.config/torchsnap/release.env`, or `TORCHSNAP_RELEASE_ENV`) and are
loaded only for the signing and notarizing steps. It stages nothing and
publishes nothing; the DMG is `target/bundle/Torchsnap.dmg` and reports
the version in `crates/torchsnap-app/Cargo.toml`. `just release-build`
makes its DMG the same way.

Sign anything meant for other people. An unsigned bundle fails
`syspolicy_check distribution` with the fatal error "Code has no
resources but signature indicates they must be present", and macOS
reports a downloaded copy as damaged.

### Ad-hoc signing

```sh
just signed-bundle
```

No Apple account is involved. Users who download the DMG in a browser
still see a Gatekeeper warning on first launch and approve the app once
under System Settings → Privacy & Security → "Open Anyway", which asks
for an administrator password.

### Developer ID signing and notarization

Notarization needs a paid Apple Developer account and a
"Developer ID Application" certificate. With the variables below set,
`just signed-bundle` signs with the Developer ID instead of ad-hoc, and
`just notarized-bundle` and `tools/notarize` submit to Apple's notary
service and staple the ticket. Without credentials, or with an ad-hoc
identity, they skip the submission and say so. `just release-build`
runs all of this (see [Releasing](#releasing)).

Signing:

| Variable | Value |
| --- | --- |
| `APPLE_SIGNING_IDENTITY` | The certificate's keychain identity, e.g. `Developer ID Application: <Name> (<Team ID>)` |

The certificate and its private key have to be in the keychain.

Notarization, with an App Store Connect API key:

| Variable | Value |
| --- | --- |
| `APPLE_API_ISSUER` | Issuer ID of the key |
| `APPLE_API_KEY` | Key ID |
| `APPLE_API_KEY_PATH` | Path to the downloaded `.p8` key file |

Or with an Apple ID: `APPLE_ID`, `APPLE_PASSWORD` (an app-specific
password) and `APPLE_TEAM_ID`.

### Checking a build

```sh
tools/verify-bundle target/bundle/Torchsnap.app --signed --check-helpers --stapled
codesign -dv --entitlements - target/bundle/Torchsnap.app
syspolicy_check distribution target/bundle/Torchsnap.app
```

`tools/verify-bundle --signed --check-helpers` checks that the
signature verifies deeply and strictly, that the hardened runtime flag
is set and that the two entitlements are present.
Each helper executable in `Contents/MacOS` carries its own signature
with the identifier `packaging/helpers.toml` gives it, the hardened
runtime and no entitlements. The app then runs its hidden
`--check-helpers` mode, which compiles a small component in the compile
helper and runs the result. `--stapled` also validates the ticket.
Without `--signed` it checks an unsigned bundle.

A signed build shows `flags=0x10002(adhoc,runtime)` for ad-hoc or
`flags=0x10000(runtime)` for Developer ID, plus the two entitlements.
`syspolicy_check` reports only a warning for an ad-hoc build. For a
notarized build, `spctl -a -vv -t exec <app>` reports
`source=Notarized Developer ID`, and so does
`spctl -a -vv -t open --context context:primary-signature <dmg>` for its
DMG. `xcrun stapler validate <app or dmg>` confirms the stapled ticket.

## Releasing

Releases are built, notarized and published from a Mac, not from CI, so
no signing credentials are stored in GitHub (ADR 0024). Each release
carries one Apple silicon DMG named `Torchsnap.dmg` (ADR 0024), and the
Linux files `Torchsnap-x86_64.AppImage` (with its `.sig`) and
`Torchsnap-x86_64.tar.gz` (ADR 0090). `just release-build` builds them
too; see [The Linux files](#the-linux-files).

### One-time setup

- The "Developer ID Application" certificate with its private key in the
  login keychain.
- An App Store Connect API key (`.p8` file, Key ID, Issuer ID).
- `~/.config/torchsnap/release.env`, or another file named by
  `TORCHSNAP_RELEASE_ENV`:

  ```sh
  APPLE_SIGNING_IDENTITY="Developer ID Application: <Name> (<Team ID>)"
  APPLE_API_ISSUER="<Issuer ID>"
  APPLE_API_KEY="<Key ID>"
  APPLE_API_KEY_PATH="$HOME/.appstoreconnect/private_keys/AuthKey_<Key ID>.p8"
  TORCHSNAP_UPDATER_KEY_PATH="$HOME/.config/torchsnap/updater.key"
  TORCHSNAP_UPDATER_KEY_PASSWORD="<updater key password>"
  ```

  The password may also be named `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`,
  the name of earlier `release.env` files. `tools/with-release-env`
  loads the file for the steps that need credentials only, and the key
  travels as a path. A variable that is already set in the shell wins
  over the file. Without a file, the signing recipes sign ad hoc.

- The updater signing key at `TORCHSNAP_UPDATER_KEY_PATH` (ADR 0025).
  Its public key is `packaging/updater/pubkey.txt`, so installed apps
  only accept updates signed with this key. Restore key and password
  from the password manager. A new key pair cuts off every installed
  app from updates, and the repository has no recipe that makes one.

- The GitHub CLI `gh`, logged in with push access to this repository
  and allowed to start workflows in `jakobwesthoff/torchsnap-web` and
  `jakobwesthoff/homebrew-tap`.

### The Linux files

The Mac signs and publishes the release, and it builds the Linux files as
well, in the container of `packaging/linux/Containerfile` (ADR 0090), with
Docker (OrbStack, for example) or podman. `just release-build <version>`
starts with them: it uses the files staged in `target/release-dist-linux/`
when they are for this version and this commit and match the checksums in
`linux.json`, and otherwise runs `just release-build-linux <version>`. That
recipe builds the AppImage and the tarball in the container from the
checked-out commit (`main` equal to `origin/main`), signs the AppImage
inside it, with the release file and the updater key mounted read-only
(see One-time setup), and stages the files, the signature and `linux.json`
(version, commit and SHA-256 of both files) in `target/release-dist-linux/`.

A Linux machine with podman or Docker can build them instead: run `just
release-build-linux <version>` there, with the release file and the
updater key in place, and copy `target/release-dist-linux/` to the same
place in the checkout on the Mac. `release-build` uses the copy as long as
it fits.

### Making a release

The steps run in this order; each one checks what the earlier ones left.

1. Set the new version in `crates/torchsnap-app/Cargo.toml` and update
   its entry in `Cargo.lock` (for example with `cargo check`).
   `just release-check-version <version>` checks both. Set the tag
   `v<version>` in the git source that the comment in
   `gadgets/template/Cargo.toml` names, in the SDK lines of
   `gadgets/template/README.md` and `gadgets/gadget-sdk/README.md`, and
   in the `cargo install` lines of `gadgets/template/README.md`,
   `tools/gadget-tool/README.md` and `docs/api/gadget-development.md`.
2. In `CHANGELOG.md`, turn `[Unreleased]` into `## [<version>] - <today>`,
   start a new empty `[Unreleased]` section, and add the link definition
   `[<version>]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v<version>`
   at the end of the file. The section becomes the release notes on
   GitHub and in the app's update window. The window draws headings,
   paragraphs, nested lists, code blocks, emphasis, strong text, code and
   links, and drops raw HTML and images. A link keeps its target only
   when it is an `http` or `https` URL. A test in `torchsnap-ui` checks
   that every dated section parses.
3. Commit and push to `main`. The torchsnap-docs and torchsnap-web
   changes for the release are on their `next` branches and stay
   unpublished until step 7.
4. `just release-build <version>` checks that the working tree is clean
   and `main` equals `origin/main`, that no tag `v<version>` exists, all
   of the above, and that the version is greater than the one the live
   feed serves (`TORCHSNAP_RELEASE_SKIP_FEED_CHECK=1` skips that check).
   It first runs `just release-real-archive-tests`, which downloads the
   published 0.16.0 `Torchsnap.app.tar.gz` (57 MiB) from github.com into
   `~/.cache/torchsnap/release/real-archives/0.16.0/` (another cache
   directory: `TORCHSNAP_RELEASE_CACHE`), checks it against a pinned
   SHA-256 and runs the ignored tests that verify and unpack it with the
   updater's own code. A failed download, a checksum mismatch or a
   failing test stops the release; a cached archive is not fetched
   again. It then gets the Linux files (previous section), runs
   `just fullcycle`, `just signed-dmg` (builds the
   bundle, signs and notarizes the app, builds, signs and notarizes the
   DMG) and `just update-archive`, which verify the app inside the update
   archive and inside the DMG (mounted read-only), and stages in
   `target/release-dist/`:
   `Torchsnap.dmg`, the update archive `Torchsnap.app.tar.gz` with its
   `.sig`, the three Linux files, and `release.json`, the update feed
   written by `tools/release-feed` (ADR 0025) with the `darwin-aarch64`
   and the `linux-x86_64` entry. It needs network access to Apple's
   timestamp and notarization services. Leave the working tree alone
   while it runs: it refuses to stage a build that changed tracked
   files.
5. Try the staged DMG. Do not commit to `main` between this step and
   the next: `release-publish` only publishes what was staged for the
   current commit.
6. `just release-publish <version>` tags `v<version>`, pushes the tag and
   creates the GitHub release "Torchsnap <version>" with those seven
   files. The notes are the CHANGELOG section plus the installation link
   and the SHA-256 of the DMG, the AppImage and the tarball. For a stable version it then starts the
   torchsnap-web deploy (`gh workflow run deploy.yml -R
   jakobwesthoff/torchsnap-web`) and waits for the feed to serve the
   new version (`TORCHSNAP_FEED_POLL_TIMEOUT`, 1200 seconds by default,
   asking every `TORCHSNAP_FEED_POLL_INTERVAL`, 30 seconds by default).
   If starting the deploy fails, the release is published anyway; run
   that command by hand. If the feed is late, the recipe reports it and
   does not fail.
7. Publish the documentation and the website for the release: in
   torchsnap-docs and in torchsnap-web, fast-forward `main` to `next`
   and push `main`, which deploys docs.torchsnap.app and torchsnap.app
   (torchsnap-docs README "Releasing" and its ADR 0003, torchsnap-web
   `web/README.md` "Releasing" and its ADR 0010).
8. Once the deploy has finished, check that
   `https://torchsnap.app/updates/latest.json` names the new version.
   GitHub Pages sends it with `cache-control: max-age=600`, so installed
   apps and the check may see the previous file for up to ten minutes.
   Installed apps offer the update from then on.
9. Merge the cask bump in `jakobwesthoff/homebrew-tap`. The tap's daily
   bump opens a pull request that sets the Torchsnap cask to the new
   version; `gh workflow run autobump.yml -R jakobwesthoff/homebrew-tap`
   opens it right away. Merge it on GitHub once its tests pass.

A version with a pre-release part, such as `0.10.0-beta.1`, becomes a
GitHub prerelease and is not marked latest, so the download link on
torchsnap.app keeps serving the last stable release. `release-publish`
starts no website deploy for it, so the update feed keeps naming the
last stable release and installed apps are never offered a prerelease.
The cask bump in the Homebrew tap skips it as well, and step 7 is left
out, so docs.torchsnap.app keeps describing the last stable release.
Its CHANGELOG section is left out of the `releases` notes of later
feeds.

If the build must change, fix it on `main` and run `release-build` again.

### The update archive and the feed

`just update-archive`, which `release-build` runs, packs the notarized
app into `target/bundle/Torchsnap.app.tar.gz` and signs the archive with
the repository's own tool:

```sh
cargo run --release -p torchsnap-sign-update -- \
  --key-file "$TORCHSNAP_UPDATER_KEY_PATH" --version <version> \
  --file target/bundle/Torchsnap.app.tar.gz \
  --pubkey-file packaging/updater/pubkey.txt
```

The tool writes `Torchsnap.app.tar.gz.sig`, the feed's `signature`. It
reads the key's password from `TORCHSNAP_UPDATER_KEY_PASSWORD`, else from
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, and never from an argument. Before
it writes the file it checks its own output against the public key and
the version. It also takes the key file the Tauri signer wrote.

Then `update-archive` unpacks the archive and runs the app inside it with
the hidden `--verify-update <archive> <signature file> <version>`
argument. That run happens before any other start step and opens no
window. It applies the check an installed app applies to a download: the
signature against the release key compiled into the binary, the signed
version and the layout of the archive, including the version in its
`Info.plist`. It exits with 0 for a valid update, 1 for an invalid one
and 2 for wrong arguments.

`release.json` carries `min_macos` as one top-level value for the newest
release, taken from `packaging/macos/min-macos`. The entries of
`releases` carry none. A Mac below it is told in the update window which
macOS the update needs and downloads nothing.

### Trying an update on this Mac

`tools/update-rehearsal` runs a whole self-update on this Mac without a
password, without writing to `/Applications` and without touching the real
profile. `tools/update-rehearsal` creates a scratch directory with:

- a throwaway key pair (`torchsnap-sign-update --generate-test-key`)
  instead of the release key,
- two ad-hoc signed bundles, 9.0.0 and 9.0.1, assembled from one binary
  built with the `test-update-trust` feature,
- a feed on `127.0.0.1` that `tools/serve-feed` serves from the scratch
  directory. The server logs one `METHOD path status` line per request.

It starts the 9.0.0 bundle on a profile in the scratch directory, drives
it through the control channel with `update.check`, `update.install` and
`update.status`, and asserts that the new version is in place and signed,
that the app restarted into the same profile, that the launcher was shown
once and that nothing was left behind.

The variants `--fail bad-signature`, `--fail wrong-version` and
`--fail old-os` break one thing each and assert that the update is
refused and 9.0.0 stays installed. `--binary <path>` takes a prebuilt
`test-update-trust` binary and `--keep` keeps the scratch directory. No
release recipe builds with `test-update-trust`.

### How installed apps check

An app with automatic checks on asks the feed 10 seconds after it starts.
On a first start it waits until the Welcome window is finished. After
that it looks at the clock every 15 minutes and checks when the last
successful check is 24 hours old. A failed check is tried again after an
hour. `TORCHSNAP_UPDATE_INTERVAL=<seconds>` replaces the 24 hours.

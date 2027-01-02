# Signing and releasing Torchsnap

This page is for whoever cuts a Torchsnap release. It walks you through
the one-time setup and the steps from the version bump to the Homebrew
cask. After that it covers what the release recipes do for you: signing
and notarizing on macOS, and the signed update that installed apps
download. For everyday work on the code, see
[development.md](development.md).

> [!NOTE]
> A release needs the Developer ID certificate, the notarization key and
> the updater key. None of them is stored in GitHub, so CI can't make a
> release. You build, sign and publish it on your own Mac, where you keep
> all three.

## Releasing

A release on GitHub carries these files:

- `Torchsnap.dmg`, the Apple silicon disk image people download.
- `Torchsnap.app.tar.gz` and its `.sig`, the update archive installed Macs
  fetch.
- `Torchsnap-x86_64.AppImage` with its `.sig`, and
  `Torchsnap-x86_64.tar.gz`, the Linux files for x86_64.
- The same files for `aarch64`.
- `release.json`, the update feed, with one entry each for
  `darwin-aarch64`, `linux-x86_64` and `linux-aarch64`.

Two recipes do the work. `just release-build <version>` builds, signs and
stages them all, and `just release-publish <version>` puts them on
GitHub. In between you get to try the staged DMG before anything is
public. Before you run them the first time, your Mac needs some setup.

### One-time setup

You need four things on the Mac:

- The "Developer ID Application" certificate with its private key in the
  login keychain. That takes a paid Apple Developer account.
- An App Store Connect API key: the `.p8` file, its Key ID and the Issuer
  ID. Notarization signs in with it.
- The updater key and its password. Installed apps accept only updates
  signed with this key, since its public half,
  `packaging/updater/pubkey.txt`, is built into every release. Get both
  from whoever holds them, and keep them somewhere safe, such as a
  password manager.
- The GitHub CLI `gh`, logged in with push access to this repository and
  allowed to start workflows in `jakobwesthoff/torchsnap-web` and
  `jakobwesthoff/homebrew-tap`.

> [!IMPORTANT]
> Avoid making a new updater key pair. Every installed app trusts only
> the public key it was built with, so none of them accepts an update
> signed with a new key. Their users would have to download and install
> the next release themselves. Only a serious security incident, such as
> a leaked private key, is worth that cost.

The paths and IDs go into the release file
`~/.config/torchsnap/release.env`, or into the file that
`TORCHSNAP_RELEASE_ENV` names:

```sh
APPLE_SIGNING_IDENTITY="Developer ID Application: <Name> (<Team ID>)"
APPLE_API_ISSUER="<Issuer ID>"
APPLE_API_KEY="<Key ID>"
APPLE_API_KEY_PATH="$HOME/.appstoreconnect/private_keys/AuthKey_<Key ID>.p8"
TORCHSNAP_UPDATER_KEY_PATH="$HOME/.config/torchsnap/updater.key"
TORCHSNAP_UPDATER_KEY_PASSWORD="<updater key password>"
```

The build itself never sees this file. `tools/with-release-env` reads it
only for the steps that sign or notarize something, and the updater key
travels as a path. A variable you've already set in your shell wins
over the file.

### Making a release

Each step checks what the earlier ones left, so run them in this order.

1. **Bump the version.** Torchsnap's version is that of the crate
   `torchsnap-app`; the other crates keep their own. Set it in
   `crates/torchsnap-app/Cargo.toml` and
   update its entry in `Cargo.lock`, for example with `cargo check`.
   `just release-check-version <version>` checks both.
2. **Point gadget authors at the new tag.** The template, the SDK README,
   the gadget tool's README and the gadget guides name the release tag
   that authors build against, such as `tag = "v0.17.0"`,
   `--tag v0.17.0` or a link to `tree/v0.17.0`. With torchsnap-docs
   checked out next to this repository, this search finds every place in
   both:

   ```sh
   rg -n 'tag = "v[0-9]|--tag v[0-9]|tree/v[0-9]' --glob '!CHANGELOG.md' --glob '!todos/**' . ../torchsnap-docs/src
   ```

   Set each one to `v<version>`. The torchsnap-docs change goes to its
   `next` branch.
3. **Take a copy of the gadget API.** `just api-snapshot` writes the API
   this release ships into `gadgets/released-api/`, and the next release
   is checked against it. Commit it with the version bump.
   [gadgets/released-api/README.md](../gadgets/released-api/README.md#changing-the-gadget-api)
   explains what the check refuses.
4. **Date the CHANGELOG.** Turn `[Unreleased]` into
   `## [<version>] - <today>`, start a new empty `[Unreleased]` section,
   and add
   `[<version>]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v<version>`
   at the end of the file. Use the day you run `release-build`, as it
   refuses a section with another date. The section becomes the release
   notes, see [The release notes](#the-release-notes).
5. **Commit and push to `main`.** The torchsnap-docs and torchsnap-web
   changes for the release wait on their `next` branches until step 9.
6. **Build:** `just release-build <version>`. Run it with network access,
   since signing and notarizing talk to Apple's servers. It checks
   everything it can before the long build starts, so a release that
   can't succeed fails early:
   - the version, the git state (on `main`, clean, equal to
     `origin/main`, no tag `v<version>` yet) and the CHANGELOG section,
   - that the version is newer than the one the live feed serves
     (`TORCHSNAP_RELEASE_SKIP_FEED_CHECK=1` skips this check),
   - the credentials, including a Developer ID in your keychain,
   - the gadget API copy from step 3,
   - and that the updater still reads a real published archive, see
     [The real-archive check](#the-real-archive-check).

   Then it gets the Linux files (see [The Linux files](#the-linux-files)),
   runs `just fullcycle` and `just test-tools`, and builds, signs and
   notarizes the app. After that it packs and signs the update archive, and
   builds, signs and notarizes the DMG. It ends by staging the release files
   in `target/release-dist/`.

   Leave the working tree alone while it runs. It refuses to stage a
   build that changed a tracked file.
7. **Try the staged DMG.** Open it and look at its window in Finder, with
   the app on the left, the `Applications` folder on the right and the
   background picture behind them. No test sees what Finder draws. Don't
   commit to `main` until step 8 is done: `release-publish` publishes only
   what was staged for the current commit.
8. **Publish:** `just release-publish <version>`. It checks that the
   staged files are the ones `release-build` made, tags `v<version>`,
   pushes the tag and creates the GitHub release "Torchsnap <version>"
   with the staged files. Its notes are the CHANGELOG section, a link to
   the installation guide and the SHA-256 of the DMG, the AppImage and the
   tarball.

   For a stable version it then starts the torchsnap-web deploy and waits
   until the feed serves the new version, up to
   `TORCHSNAP_FEED_POLL_TIMEOUT` seconds (1200 by default), asking every
   `TORCHSNAP_FEED_POLL_INTERVAL` seconds (30 by default). A late feed
   gets reported, not treated as a failure. If the deploy doesn't start,
   the release is already published and the recipe stops with an error.
   Start the deploy by hand then:

   ```sh
   gh workflow run deploy.yml -R jakobwesthoff/torchsnap-web
   ```

9. **Publish the docs and the website.** In torchsnap-docs and in
   torchsnap-web, fast-forward `main` to `next` and push `main`. That
   deploys docs.torchsnap.app and torchsnap.app. Each repository's README
   has a "Publishing" section with the details.
10. **Check the feed.** Once the deploy is done,
    `https://torchsnap.app/updates/latest.json` should name the new
    version. GitHub Pages sends it with `cache-control: max-age=600`, so
    you and installed apps may see the previous file for up to ten
    minutes. From then on, installed apps offer the update.
11. **Merge the Homebrew cask bump.** A daily job in
    `jakobwesthoff/homebrew-tap` opens a pull request that sets the
    Torchsnap cask to the new version. If you don't want to wait,
    `gh workflow run autobump.yml -R jakobwesthoff/homebrew-tap` opens it
    right away. Merge it on GitHub once its tests pass.

If the build has to change after step 6, fix it on `main` and run
`release-build` again.

### Pre-releases

A version with a pre-release part, such as `0.18.0-beta.1`, becomes a
GitHub prerelease and isn't marked latest. Only people who download it
from GitHub get it:

- The download link on torchsnap.app keeps serving the last stable
  release.
- `release-publish` starts no website deploy, so the update feed keeps
  naming the last stable release, and installed apps are never offered a
  prerelease.
- The Homebrew cask follows GitHub's latest release, so it skips the
  prerelease.
- You skip step 9, so docs.torchsnap.app keeps describing the last stable
  release.

Later feeds leave the prerelease's CHANGELOG section out of their release
notes.

### The release notes

The app's update window shows the CHANGELOG section of every version
since the installed one, so write the section for the people reading it
there. The window draws headings, paragraphs, nested lists, code blocks,
emphasis, strong text, code and links. It drops raw HTML and images, and
a link keeps its target only when that is an `http` or `https` URL. A
test in `torchsnap-markdown` checks that every dated section parses.

Write the section of a stable version against the last stable version,
with the changes its betas already listed, because the feed leaves the
beta sections out. Those stay below it in the CHANGELOG. Keep each section
under 32 KiB, as the update window cuts longer notes.

### The real-archive check

Before it builds anything, `release-build` runs
`just release-real-archive-tests`. That downloads the update archive of
release 0.16.0 from GitHub, checks it against a pinned SHA-256 and runs
two ignored tests that verify and unpack it with the updater's own code.
So the updater you're about to ship still handles an archive that's out
in the world.

The download is cached in `~/.cache/torchsnap/release/real-archives/0.16.0/`,
and `TORCHSNAP_RELEASE_CACHE` names another cache directory. A failed
download, a checksum mismatch or a failing test stops the release.

### The Linux files

The Mac builds the Linux files too, in the container of
`packaging/linux/Containerfile`, once for x86_64 and once for aarch64. The
recipes use podman when it's installed and Docker otherwise, OrbStack for
example. An Apple silicon Mac runs the aarch64 container natively and the
x86_64 one emulated.

`release-build` starts with them. If `target/release-dist-linux/` holds
files for this version and this commit that still match the checksums in
its `linux.json`, it uses those. Otherwise it runs
`just release-build-linux <version>`, which:

1. builds the AppImage and the tarball of each architecture in a container
   of that architecture from the checked-out commit, which has to be a
   clean `main` equal to `origin/main`,
2. signs each AppImage inside its container with the updater key, with the
   release file and the key mounted read-only,
3. and stages the files, the signatures and `linux.json` (version,
   commit and the SHA-256 of each AppImage and tarball) in
   `target/release-dist-linux/`.

A Linux machine with podman or Docker can build them as well, if it can
run containers of both architectures. An x86_64 host runs the aarch64
container through qemu, which builds slowly and cannot start the aarch64
`appimagetool`, so it is not a way to make a release. Run
`just release-build-linux <version>` there, with the release file and the
updater key in place, and copy `target/release-dist-linux/` to the same
place in the checkout on the Mac. `release-build` uses the copy as long
as it fits.

## Signing macOS builds

`just release-build` does all the signing for you. This section is for
when you want a signed build outside a release, or want to know what
happens inside.

`just bundle` leaves `target/bundle/Torchsnap.app` unsigned, so lldb can
still attach to a local build. Instruments' Allocations needs a copy
signed with `get-task-allow`, and
[Profiling with Instruments](development.md#profiling-with-instruments)
has the commands for it.

Anything you hand to other people has to be signed, though. An unsigned
bundle fails `syspolicy_check distribution` with "Code has no resources
but signature indicates they must be present", and macOS calls a
downloaded copy damaged.

The signing recipes build on each other, and each one runs the ones
before it:

| Recipe | What it adds |
|---|---|
| `just signed-bundle` | Builds the bundle, signs it with the hardened runtime and the entitlements in `packaging/macos/Entitlements.plist`, and checks it with `tools/verify-bundle --signed --check-helpers`. Gadget code needs these entitlements to run under the hardened runtime. |
| `just notarized-bundle` | Notarizes the signed app and staples the ticket. |
| `just signed-dmg` | Builds the DMG from the notarized app, signs and notarizes the DMG, and checks with `tools/check-notarized` that Gatekeeper accepts the DMG and the app in it. |

`just dmg` builds the bundle and packs it into the styled DMG, without
signing or notarizing anything. Its window layout is
`packaging/macos/dmg-settings.py` and its background picture
`assets/dmg-background/dmg-background.tiff`.

`just signed-dmg` works from the working tree on any branch, so it's the
recipe for a build you hand to a few testers. It needs a Developer ID and
fails before it builds anything without one. It stages and publishes
nothing: the DMG ends up in `target/bundle/Torchsnap.dmg` and carries the
version from `crates/torchsnap-app/Cargo.toml`. `release-build` makes its
DMG the same way.

### Ad hoc or Developer ID

`signed-bundle` signs with `APPLE_SIGNING_IDENTITY`, from your shell or
the release file. When neither sets it, it signs ad hoc.

An ad hoc build needs no Apple account. People who download its DMG in a
browser still see a Gatekeeper warning on the first launch. They have to
approve the app once under System Settings → Privacy & Security → "Open
Anyway", which asks for an administrator password.

A Developer ID build can be notarized, and then Gatekeeper lets it
through without that warning. Set the certificate's keychain identity,
such as `Developer ID Application: <Name> (<Team ID>)`, as
`APPLE_SIGNING_IDENTITY`, with the certificate and its private key in
the keychain. For notarization, set either an API key or an Apple ID:

| With | Variables |
|---|---|
| An App Store Connect API key | `APPLE_API_ISSUER` (Issuer ID), `APPLE_API_KEY` (Key ID), `APPLE_API_KEY_PATH` (the `.p8` file) |
| An Apple ID | `APPLE_ID`, `APPLE_PASSWORD` (an app-specific password), `APPLE_TEAM_ID` |

When both are set, the API key wins. `notarized-bundle` then submits the
app to Apple's notary service through `tools/notarize` and staples the
ticket. With an ad hoc identity or without credentials, it skips the
submission and says so.

### Checking a signed build

The recipes check every build they sign. To look at one yourself:

```sh
tools/verify-bundle target/bundle/Torchsnap.app --signed --check-helpers --stapled
codesign -dv --entitlements - target/bundle/Torchsnap.app
syspolicy_check distribution target/bundle/Torchsnap.app
```

`tools/verify-bundle --signed --check-helpers` checks that:

- the signature verifies deeply and strictly, with the hardened runtime
  flag and the two entitlements,
- each helper program in `Contents/MacOS` has its own signature, with the
  identifier `packaging/helpers.toml` gives it, the hardened runtime and
  no entitlements,
- and the signed app can still compile and run WebAssembly code. The
  tool starts it in a hidden mode that compiles a small component in the
  compile helper and runs the result.

`--stapled` also validates the ticket.

In `codesign`'s output, an ad hoc build shows
`flags=0x10002(adhoc,runtime)` and a Developer ID build
`flags=0x10000(runtime)`, both with the two entitlements.
`syspolicy_check` reports only a warning for an ad hoc build. For a
notarized build, `spctl -a -vv -t exec <app>` reports
`source=Notarized Developer ID`, and so does
`spctl -a -vv -t open --context context:primary-signature <dmg>` for its
DMG. `xcrun stapler validate <app or dmg>` confirms the stapled ticket.

## The update archive and the feed

On macOS, installed apps update themselves in two steps. They read the feed,
`release.json`, which torchsnap.app serves as `/updates/latest.json`.
When it names a newer version, they download the archive it points to
and install the app inside. Only the archive is signed, with the updater
key, and the app checks that signature before it installs anything.

On Linux the app reads the same feed and shows that a newer version
exists. It installs nothing itself.

The update window also has "Download in Browser", on both systems. It
opens the file of the offered release that fits the running install:
`Torchsnap.dmg`, or on Linux the AppImage or the tarball of the machine's
architecture. `release_file.rs` of `torchsnap-updates` builds the address
from those names, so a renamed release file has to change there too.

> [!IMPORTANT]
> Installed releases 0.12 to 0.16 still update through
> `tauri-plugin-updater`. They read the same feed, trust the same key and
> install the same archive. A change to the feed or to the archive has to
> stay readable for them, or they can't update any more. That's why the
> feed keeps the fields those releases read (`version`, `pub_date`,
> `notes`, `platforms`), and why our signing tool writes the signature in
> the format they check.

`just update-archive`, which `release-build` runs, packs the notarized
app into `target/bundle/Torchsnap.app.tar.gz` and signs it with our own
tool:

```sh
cargo run --release -p torchsnap-sign-update -- \
  --key-file "$TORCHSNAP_UPDATER_KEY_PATH" --version <version> \
  --file target/bundle/Torchsnap.app.tar.gz \
  --pubkey-file packaging/updater/pubkey.txt
```

It writes `Torchsnap.app.tar.gz.sig`, which goes into the feed. The
tool reads the key's password from the environment only, never from an
argument. Before it writes the file, it checks its own signature against
the public key and the version.

Then `update-archive` makes sure an installed app would accept the
archive. It unpacks it and runs the app inside with the hidden argument
`--verify-update <archive> <signature file> <version>`. That run opens no
window and applies the same check an installed app applies to a
download: the signature against the key built into the binary, the
signed version, and the layout of the archive, including the version in
its `Info.plist`. It exits with 0 for a valid update, 1 for an invalid
one and 2 for wrong arguments.

`tools/release-feed` writes `release.json`. Besides the newest version
and its archives, the feed carries the release notes of every stable
version, so the update window can show everything that changed since the
installed one. It also names the macOS the update needs, taken from
`packaging/macos/min-macos`. A Mac below it learns in the update window
which macOS the update needs, and downloads nothing.

### How installed apps check

With automatic checks on, the app asks the feed 10 seconds after it
starts. On a first start it waits until the Welcome window is done, and
then another 60 seconds. After that it looks at the clock every 15 minutes
and checks again once the last successful check is 24 hours old. A failed check gets another
try after an hour. `TORCHSNAP_UPDATE_INTERVAL=<seconds>` replaces the
24 hours.

### Trying an update on this Mac

To see a whole self-update without a real release, run
`tools/update-rehearsal`. It does one on this Mac without a password,
without writing to `/Applications` and without touching your real
profile. It sets up a scratch directory with:

- a throwaway key pair instead of the updater key,
- two ad hoc signed bundles, 9.0.0 and 9.0.1, made from one binary built
  with the `test-update-trust` feature,
- and a feed on `127.0.0.1`, served from the scratch directory by
  `tools/serve-feed`, which logs one `METHOD path status` line per
  request.

It starts the 9.0.0 bundle on a profile in the scratch directory and
drives it through the control channel with `update.check`,
`update.install` and `update.status`. Then it checks that the new version
is in place and signed, that the app restarted into the same profile,
that the launcher showed once and that nothing was left behind.

The variants `--fail bad-signature`, `--fail wrong-version` and
`--fail old-os` each break one thing and check that the update is
refused and 9.0.0 stays installed. `--binary <path>` takes a prebuilt
`test-update-trust` binary, and `--keep` keeps the scratch directory. No
release recipe builds with `test-update-trust`, so that feature never
ships.

# 70. Release Linux as an AppImage and a tarball built in a Debian 12 container and published with the Mac release

Date: 2026-12-11

## Status

Accepted

Amends [24. Assemble, sign, notarize and package the macOS release as one Apple silicon DMG and publish releases locally](0024-assemble-sign-notarize-and-package-the-macos-release-as-one-apple-silicon-dmg-and-publish-releases-locally.md)

Amends [25. Deliver updates through a signed feed on torchsnap.app, with an own client that installs by the atomic swap on macOS and links the release page on Linux](0025-deliver-updates-through-a-signed-feed-on-torchsnap-app-with-an-own-client-that-installs-by-the-atomic-swap-on-macos-and-links-the-release-page-on-linux.md)

Amends [42. Ship the Rust crates' licence texts with cargo-about](0042-ship-the-rust-crates-licence-texts-with-cargo-about.md)

Amended by [79. Release the Linux files for aarch64 next to x86_64](0079-release-the-linux-files-for-aarch64-next-to-x86-64.md): the Linux files are built for aarch64 too, in a container of its own.

## Context

ADR 24 releases one DMG from the maintainer's Mac. ADR 25 names a signed
`linux-x86_64` feed entry for every release and leaves writing it to the
Linux release work. ADR 65 fixes the install layout, `bin/` and
`share/torchsnap/` below a prefix.

## Decision

**Two files, x86_64 only.** Every release carries `Torchsnap-x86_64.AppImage`
and `Torchsnap-x86_64.tar.gz`, with `.sig` for the AppImage. The names
carry no version. The tarball unpacks into
`Torchsnap-<version>-x86_64/`, the install prefix of ADR 65 plus
`install.sh` and `uninstall.sh`. `install.sh` copies the prefix into
`~/.local` without root and writes the desktop file with the absolute,
quoted path of the installed executable. `uninstall.sh` removes those
files and keeps the data under `app.torchsnap`. The AppImage registers
nothing on the system.

**The bundle.** `just bundle` on Linux builds the release binary with the
remap flags of the macOS bundle, assembles the prefix
(`tools/bundle-app --platform linux`, manifest
`packaging/linux/resources.manifest`) and checks it with
`tools/verify-bundle --platform linux`. The check covers the ELF
files, the libraries they name (`packaging/linux/needed-libraries.txt`),
the newest glibc symbol they need (`packaging/linux/max-glibc`, 2.35, only
when `TORCHSNAP_CHECK_GLIBC=1`, which the container image sets),
the required files, the gadget archives, the mascot pack, the desktop
file and the paths of the build machine. No system library is bundled.
`just bundle-smoke` runs the same assembly and check on the debug binary,
without the glibc and path checks.

**The icon.** `tools/build-linux-icon` makes the Linux icon from the SVG
of the app icon (ADR 29): inset to 896 of 1024 and clipped to a rounded
square with a corner radius of 180. It writes an SVG and PNGs of 16, 24,
32, 48, 64, 128, 256 and 512 px to `packaging/linux/icons/` with
`rsvg-convert`. The outputs are tracked and the tool is not pinned
(ADR 30).

**The container.** The release is built in `packaging/linux/Containerfile`,
Debian 12 with glibc 2.36, run by `tools/linux-container` (`just
linux-container <recipe>`) with podman or Docker as a `linux/amd64`
image. The Rust version and the cargo-about version come from the pins the
macOS release uses. appimagetool 1.9.1 and the type2-runtime 20251108 are
downloaded by release tag and checked by SHA-256. The type2-runtime starts
every AppImage. It is MIT-licensed and contains statically linked musl
libc, libfuse (LGPL-2.1), squashfuse, libzstd and zlib. It has an entry
in `THIRD-PARTY-NOTICES` with the address of its source.

**Signing.** `just update-archive` on Linux signs the AppImage with the
updater key, with the tool and checks of the macOS archive. The signing
command runs in the container. The release file and the key are mounted
into it read-only and only by `release-build-linux`; `tools/with-release-env`
hands the password to the signing command only.

**Release order.** `just release-build <version>` on the Mac first has the
Linux files. It uses the ones staged in `target/release-dist-linux/` when
they are for this version and commit and match the SHA-256 in `linux.json`,
and otherwise runs `just release-build-linux <version>`, which builds the
AppImage and the tarball in the container (Docker on the Mac, podman on
Linux), signs the AppImage and stages the files and `linux.json`
(version, commit, SHA-256 of both files). A Linux machine can run
`release-build-linux` and the directory can be copied to the Mac. The Mac
then builds macOS and writes one feed with the `darwin-aarch64` and the
`linux-x86_64` entry (`tools/release-feed` checks both signatures against
the update key and the version). `just release-publish <version>` checks
the Linux files against `release.json` and uploads them with the macOS
files.

**Licences.** `tools/generate-licences` collects the crate licences of the
host target of the build (`--app-target` names another). The Noto Color
Emoji licence is a section of `ACKNOWLEDGEMENTS.txt` on every platform.

## Consequences

- A start of the AppImage mounts its file system each time. In the GNOME
  test VM the time from the shortcut to the visible launcher had a median
  of about 195 ms with the AppImage and 93 ms with the tarball install.
- `just bundle` and `just tarball` build natively on any Linux system and
  do not check the glibc outside the container. `just appimage` runs in the
  container. `release-build-linux` always builds in the container.
- The Mac release build runs a container build first when no staged Linux
  files fit.

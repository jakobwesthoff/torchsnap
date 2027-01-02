# 161. Build the Linux release in a Debian 12 container per architecture

Date: 2026-12-11

## Status

Accepted

## Context

A program for Linux usually uses the C library of the system it runs on,
called glibc. It needs at least the version of glibc that it was built
with. So if the release were built on a developer's own, new system, it
would not start on many older ones.

The release is also made on a Mac (ADR 52), which is no Linux system at all.
And it is made for two processors, `x86_64` and `aarch64` (ADR 160).

## Decision

**The files for Linux are built in a container with Debian 12.** A container
is a small Linux system of its own that runs on the Mac as well as on a
Linux machine, with podman or Docker. Debian 12 is the oldest distribution
that the release has to run on. It has glibc 2.36, and all newer
distributions run what is built there. The container is described in
`packaging/linux/Containerfile`, and `just linux-container <recipe>` runs a
recipe in it.

**The finished programs are checked for the glibc they need.** The limit is
in `packaging/linux/max-glibc`. It is 2.35, one version below that of the
container, so the release also runs on Ubuntu 22.04. `tools/verify-bundle`
checks this. It also compares the system libraries that a program needs with
a list. The release contains none of them, so a library that is not on the
list could be missing on a user's system.

**Each processor has a container of its own.** It runs as a system for that
processor, so nothing is built for a foreign one. Where the machine has
another processor, it emulates the container's. The check also makes sure
that every program in the bundle is for the right processor.

**The tools in the container have fixed versions.** Rust and the tool that
collects the licences have the same versions as in the release for macOS.
`appimagetool`, which makes the AppImage, and the small program that every
AppImage starts with are downloaded. Their checksums are in the
Containerfile, so a file that was replaced stops the build.

**The container gets the updater key only when a release is signed.**
`just release-build-linux` gives it the key and the file with the release
credentials, and the container can only read them. Only the command that
signs the AppImage gets the password in its environment.

## Consequences

- The Mac needs podman or Docker for a release, unless the files were built
  on a Linux machine (ADR 160).
- A Mac with Apple silicon runs the container for `aarch64` directly and
  emulates the one for `x86_64`. The other way round it doesn't work: on an
  `x86_64` machine, the emulated `appimagetool` for `aarch64` does not
  start. So such a machine can't make a complete release.
- `just bundle` and `just tarball` also work directly on a Linux system. The
  glibc is not checked then, and the result may not start on an older
  system.
- A new system library that Torchsnap needs has to be added to
  `packaging/linux/needed-libraries.txt`, and users may have to install it.
- The start program of the AppImage contains libfuse, which is under the
  LGPL. So `THIRD-PARTY-NOTICES` has an entry for it with the address of
  its source. Whoever raises its version updates the entry.

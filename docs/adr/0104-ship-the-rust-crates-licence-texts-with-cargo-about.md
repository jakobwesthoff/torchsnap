# 104. Ship the Rust crates' licence texts with cargo-about

Date: 2026-11-17

## Status

Accepted

## Context

Torchsnap is built from several hundred Rust crates of other authors. Some
are linked into the app and others are compiled into the gadgets that ship
with it. Most of them are under licences such as MIT, BSD or Apache-2.0.
These allow us to ship the code, but they ask that their copyright notice
and licence text come along with it.

## Decision

Each bundle build collects the licence texts anew with cargo-about, a tool
that reads the dependencies of a Rust project and writes out their licences.
The result is one text file that ships as `licenses/Rust-crates.txt` with
every install. It is built and not kept in the repository (ADR 72).

`tools/generate-licences` runs cargo-about twice, once for the app and once
for the gadgets, as the two are separate Cargo workspaces. For the app it
takes the system that the bundle is for, because macOS and Linux need
different crates. Crates that only tests use are left out. Crates that only
run during a build stay in, as they can put code of their own into the
result.

**Only licences on a list are accepted.** The list is in
`packaging/licences/about.toml`. It has the permissive licences under which
we can ship the app under its own licence, MPL-2.0. A crate that offers none
of them, or names no licence at all, makes the bundle build fail. Adding a
licence to the list is the maintainer's decision.

**The version of cargo-about is fixed** in
`packaging/licences/cargo-about-version`, and `tools/generate-licences`
refuses any other. So the same inputs give the same file. cargo-about is
installed as a program and is not part of what we ship.

**cargo-about runs offline.** It reads the texts from the crates that Cargo
has already downloaded. It also looks at the crates of other systems before
it leaves them out, so `cargo fetch` downloads all of them first.

## Consequences

- An update of a crate that brings a licence outside the list stops the
  bundle build until the maintainer decides. `just fullcycle` finds it
  earlier, as it builds a bundle from the debug binary.
- Every crate of our own, gadgets included, has `license = "MPL-2.0"` in its
  `Cargo.toml`. Without a licence there the bundle build fails.
- Whoever builds a bundle needs cargo-about in the fixed version.
  `just install` installs it.
- A crate can contain C code under another licence than the one it names.
  cargo-about does not notice that, so such a crate needs an entry of its
  own in `about.toml`.

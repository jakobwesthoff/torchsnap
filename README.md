<h1 align="center">
  <img src="assets/readme-banner/readme-banner.webp" alt="Torchsnap. Strike a key, light the way.">
</h1>

Torchsnap is a launcher you drive with the keyboard. You press a shortcut,
type a few letters, and Torchsnap finds apps, commands and whatever its
gadgets offer. Gadgets are extensions that run in a sandbox as
WebAssembly. Torchsnap runs on macOS (Apple silicon) and, in beta, on
Linux (x86_64 and aarch64).

- Download and install it from [torchsnap.app](https://torchsnap.app).
- Learn how to use it on [docs.torchsnap.app](https://docs.torchsnap.app).
- Write your own gadget with the
  [gadget development](https://docs.torchsnap.app/development/) pages.

Want to build Torchsnap yourself for daily use, on macOS or Linux?
[Building from source](https://docs.torchsnap.app/start/building-from-source/)
takes you through it. The sections below are for working on its code.

## How Torchsnap is built

Torchsnap has two halves: the app, and the gadgets it runs. You meet both
as soon as you open the repository, so this section shows how they fit
together and where each one lives.

### The app

The app is written in Rust, and [GPUI](https://gpui.rs), the UI framework
of the Zed editor, draws its windows. Its code is a
Cargo workspace at the repository root, split into crates under
`crates/`. The picture shows the crates in their layers and what each one
depends on.

![The crates of the root workspace in layers, with the crates of gadgets/ they depend on](docs/development/crates.svg)

[docs/development.md](docs/development.md) says what each crate holds and
how the layers may depend on each other (ADR 0033 and 0086). The
architecture tests in `crates/torchsnap-architecture` hold the table of
which crate may depend on which. They fail when a crate depends on one it
must not, and they run with every `just test`.

### Gadgets

A gadget is a WebAssembly component built for `wasm32-wasip2`. Its
contract with the app is the WIT in `gadgets/gadget-sdk/wit/`, and the
Rust SDK in `gadgets/gadget-sdk/` generates the bindings from it. A gadget
ships as one `.torchsnap` archive. The app runs it in wasmtime and grants
it only the permissions its manifest declares.

Because the contract is WIT, you can write a gadget in any language that
compiles to a `wasm32-wasip2` component; the app does not care which
language produced it. The SDK and the template are written in Rust, and
so is every gadget in this repository.

`gadgets/` is a Cargo workspace of its own. It holds the gadgets that
ship with the app, listed in `gadgets/bundled.toml`, a template for new
ones and the crates that host and gadgets share. A few gadgets, such as
the app launcher, are still compiled into the app, in
`crates/torchsnap-builtin-gadgets`. The goal is to turn them into WASM
gadgets wherever that is possible.

[docs/gadget-host.md](docs/gadget-host.md) explains how the host turns
gadgets on and off, routes a search to them and hands them setting
changes and shortcuts.

### Decisions

Torchsnap records its architecture decisions as ADRs in `docs/adr/`, one
file each, with the context, the decision and its consequences. When you
wonder why something is built the way it is, look there first. A new
decision gets a new ADR, and an ADR that changes an earlier one links to
it. `EDITOR=true adrs new "<title>"` creates the file.

### Around the code

The rest of the repository supports these two halves:

- `just/` and `tools/` hold the recipes and scripts for building,
  testing and releasing. The `Justfile` at the root ties them together.
- `packaging/` holds what turns a build into the macOS app and the Linux
  files.
- `assets/` holds the pictures and fonts the app ships: the emblem, the
  mascots, the icons and the emoji font.
- `todos/` holds the open work as an [ntropy](https://github.com/jakobwesthoff/ntropy)
  vault.

## Getting started

Every task in this repository runs through
[`just`](https://github.com/casey/just). Install it, then take these four
steps in a fresh checkout. They are the same on macOS and Linux.

1. `just doctor` checks the tools the recipes need. It tells you how to
   install each missing one, and fails only for the required ones.
2. `just install` generates the assets the build reads and fetches the
   crates of both workspaces.
3. `just fullcycle` runs the quality gates, so you know the checkout is
   sound before you change anything.
4. `just start` starts the app from the checkout as a debug build.

You do not install Rust by hand. `rust-toolchain.toml` pins the release
together with the `wasm32-wasip2` target, and rustup installs it the first
time `cargo` runs here.

## Working on the code

The whole test suite takes a while, so you may want to run only the tests
your change reaches while you work, and the whole suite once before the
change lands. These recipes help:

- `just test-unit <crate>` runs the unit tests of one crate.
- `just test-affected <crate>` runs the tests of that crate and of every
  crate that depends on it.
- `just test-gadget <name>` runs the tests of one gadget, and
  `just build-gadget <name>` rebuilds it.
- `just fullcycle` runs formatting, lints, all tests of the Rust code and a
  bundle check.
- `just test-tools` runs the tests of the scripts in `tools/`. Run it when
  you change them, a recipe, a packaging file or a manifest.

`just --list` shows the other recipes, each with a line on what it does.

A few habits keep the code in good shape, and we recommend them. Write
the test first, and for a bug, a test that fails before you fix it. Add
an entry to `CHANGELOG.md` for a change users will notice. Record a
decision that shapes the design as an ADR. [docs/development.md](docs/development.md) holds the details:
building and testing efficiently, lints, errors, logs, platform services
and the visual tests.

## Releases

The maintainer builds, signs and publishes releases on a Mac, not on CI
(ADR 0024). [docs/releasing.md](docs/releasing.md) has the setup and the
steps.

## License

Torchsnap is licensed under the Mozilla Public License 2.0 (MPL-2.0), see
`LICENSE`. Every source file carries the MPL header. Code adapted from
other projects is listed in `THIRD-PARTY-NOTICES`.

The Snappy mascot illustrations were created with the help of AI image
generation.

<p align="center">
  <img src="assets/snappy-emblem-feathered.svg" width="110" alt="Snappy, the owl of Torchsnap"><br>
  <strong>Light. Find. Launch.</strong>
</p>

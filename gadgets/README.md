# gadgets

This folder holds Torchsnap's WASM gadgets and the libraries they're
built with. It's a Cargo workspace of its own, with its own lockfile, and
its `.cargo/config.toml` makes `wasm32-wasip2` the default target. A
plain `cargo build --release` in here builds every gadget as a
WebAssembly component. You'll end up here when you work on a gadget, or
on the code that every gadget compiles in.

## What's in here

Not everything in here is a gadget. The workspace holds three kinds of
crates, and the host uses some of them as well.

The gadgets come first. `bundled.toml` lists the ones that ship with the
app, such as the calculator or the emoji picker. A debug build also
loads the others, such as `app-torchsnap-hello-world`, which exercises
the whole gadget pipeline, or `com-example-template`, the starting point
for a new gadget. Each gadget's directory carries its id.

Every gadget builds in a few libraries, through the SDK.
`gadget-sdk` is what a gadget author works with. It brings in
`gadget-ui` for rows, views and what a gadget asks the host to do,
`ui-kit` for the components a view is built from, and `link` for the
rule a link must pass.

A gadget's tests need a few more. The SDK's `testing` feature adds
`gadget-sql`, `gadget-manifest` and `gadget-ui-host`, so the tests check
a gadget's SQL, its manifest and its UI by the host's own rules. None of
these three ends up in a gadget's `.wasm`.

The host builds these libraries natively as well. It takes
them by path from here, so the host and the gadgets share one copy of
the types and rules between them.

`released-api/` isn't a crate. It holds the gadget API as the last
release shipped it, and the API check compares the live API against it.

## Working on a gadget

`just build-gadget <name>` builds one gadget into its directory, and a
debug build of the app loads it from there at its next start.
`just bundle-gadget <name>` builds it and also packs it into
`<name>.torchsnap`, the archive a user installs. `just test-gadget
<name>` runs the gadget's tests on your machine's target.

## Further reading

- [com-example-template/README.md](com-example-template/README.md) walks through starting a new
  gadget.
- The [gadget development](https://docs.torchsnap.app/development/) pages of the docs site are
  the guide for gadget authors.
- [released-api/README.md](released-api/README.md#changing-the-gadget-api)
  explains what to do when you change the gadget API.

# torchsnap-gadget-sdk

This crate is a library that makes writing a gadget in Rust much
easier. With it, a gadget implements one trait, calls the host's
services through ordinary Rust functions, and tests itself without the
app. The SDK also holds the contract between gadgets and Torchsnap, the
WIT files that say which calls exist in each direction. Strictly, a
gadget could do without the SDK and implement that contract itself.
You'll end up here when you change what a gadget can ask Torchsnap to
do, or how a gadget is written.

## How it fits together

The contract lives in `wit/`. `wit/torchsnap-gadget.wit` describes the
gadget's side: what Torchsnap calls in a gadget, such as a search or an
event, and what a gadget sends back. `wit/deps/host/host.wit` describes
the host's side: the services a gadget may call, such as the clipboard,
HTTP or its database. The SDK generates the Rust bindings for both once,
so a gadget doesn't build them again.

A gadget never sees those bindings. It implements the `Gadget` trait on
the type that holds its state, and `define_gadget!` connects that type
to the contract. `start` creates the state, the SDK keeps it while the
gadget is enabled and passes it to every call, and `stop` takes it back.
The answers a gadget gives, its rows and views, are types from
`torchsnap-gadget-ui`, which the SDK re-exports.

To call the host, a gadget uses the SDK's service modules, such as
`clipboard`, `http` or `sql_storage`. Each one wraps the generated calls
of one service in plain Rust functions, so the gadget doesn't touch the
bindings here either. Most services answer only when the gadget's
manifest grants their permission.
`use torchsnap_gadget_sdk::prelude::*;` brings the trait, the service
modules and the rest of what a gadget usually needs into scope.

Some of these calls take time, such as an HTTP request or a pause with
`time::sleep`. A gadget has one thread and no timers of its own, so it
can't wait for them where it is. These calls are `async` functions
instead, and a gadget awaits them inside a task (`Cmd::task`). The SDK's
small executor runs the task and polls it again whenever the host
reports that a request it waits on has finished.

Content that is too large for a gadget to hold has a type of its own,
`blobs::Blob`. The host keeps the bytes and the gadget holds a handle,
which it reads in pieces, or like a file through `reader()`. A gadget can also put a
blob on the clipboard without reading it first.

When the blob is a picture, the `images` module tells what its file says, such
as its size, and writes it in another format or a smaller size, for example as
a preview. The host does the decoding, so the gadget needs no decoder.

To keep such content, a gadget stores it in its database under a key, with
`put_blob` on a transaction. Content that arrives in pieces goes through the
writer that `create_blob` gives. `open_blob` returns the stored content as a
`Blob` again. A view shows a stored picture by its key, with
`ImageSource::Blob`.

A gadget such as a clipboard history needs to know what the user copies. With
the permission `clipboard-watch` it lists `Sub::clipboard()` among its
subscriptions. Its `update` then gets an event for each copy, and
`clipboard_watch::waiting_changes` gives it the content.

The `testing` feature replaces the host with fakes. A gadget turns it on
in its `[dev-dependencies]`, and its tests then run on your own machine.
The fakes read the gadget's manifest with the host's own parser and
check its SQL and its UI with the host's own rules, so a test fails
where the app would refuse.

## Making a change

> [!IMPORTANT]
> Every change to the WIT files changes the gadget API, and the version
> in both packages has to go up with it. `just test` compares the
> contract with the last release, and
> [released-api/README.md](../released-api/README.md#changing-the-gadget-api)
> explains what counts as a break.

To add a host service, or a call to one, start in
`wit/deps/host/host.wit`. Then give it a module in `src/` that wraps the
generated call, and a fake in `src/testing/host.rs` so gadget tests can
use it. The host's side lives in
`crates/torchsnap-gadget-runtime/src/runtime/host/`, mostly one file
per service. A service that needs a permission also needs it in the
manifest rules of `gadget-manifest`.

To change what a gadget implements, look at `src/gadget.rs` for the
`Gadget` trait and at `define_gadget!` in `src/lib.rs`, which forwards
every call of the contract to it.

To change how tasks run, look at `src/executor.rs`. Its module comment
explains the two rules that keep it sound.

## Tests

`just test-gadget gadget-sdk` runs the SDK's own tests on your machine's
target. They use the same fakes a gadget's tests use, so they cover the
`testing` feature as well. The tests sit next to the modules, in
`*_tests.rs` files.

## Further reading

- The [gadget development](https://docs.torchsnap.app/development/) pages of the docs site are the
  guide for gadget authors; [Imports](https://docs.torchsnap.app/development/interfaces/imports/) has
  every host API.
- [com-example-template/README.md](../com-example-template/README.md) starts a new gadget with
  the SDK.

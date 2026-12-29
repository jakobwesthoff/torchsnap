# torchsnap-builtin-gadgets

This crate holds the gadgets that are compiled into Torchsnap instead of
running as WASM. They implement the same gadget contract as a WASM
gadget, from `torchsnap_gadget_services::host_api`, so the host treats
both kinds alike. You'll end up here when you change one of these
gadgets.

In the long run we want no native gadgets at all. A gadget is here
because the WASM API can't yet give it what it needs, or can't yet give it
safely, as with watching the clipboard. Once the API can, the gadget is to
move to WASM.

## How it fits together

Each gadget is a module of its own, and it puts entries into the launcher
that you can search for and run. `clipboard`, for example, is a clipboard
manager. It records each clipboard change, except passwords that are marked
as such, and a view lets you browse the history and paste an entry.

A gadget implements the traits `Gadget` and `Search`. `Search` covers the
launcher entries: what the gadget lists, what it finds for a query, and
what happens when you run an entry. A gadget says what an entry does with a
Rust type of its own, its `Command`. The clipboard manager's, for example,
has `ShowHistory`, which opens the history view. The host never looks inside
a command. It gets the command as JSON with the entry and hands it back to
`execute` when you run the entry.

A gadget needs things from the operating system, such as the clipboard. Each
of these is a trait in `ports`, in the gadgets' own terms. The app
implements the ports over `torchsnap-platform` and hands them to
`register_builtin_gadgets` of `torchsnap-gadget-host`. That way this crate
never depends on the platform crate.

## Making a change

To change what a gadget offers or does, find its module. `Gadget` covers
more than the launcher entries: a gadget can also have a settings page,
global shortcuts and views of its own, as the clipboard manager does. The
host builds each gadget through `register_builtin_gadgets`, with the
capabilities that the gadget's `cap_requests()` asks for.

> [!IMPORTANT]
> Before you write a new built-in gadget, ask whether it really has to
> be native. We want to get rid of native gadgets in the long run, so
> the better way is often to extend the WASM API with what your gadget
> needs and write it as a WASM gadget.

To add a gadget anyway, write a module that implements `Gadget` and
`Search` and register it in `register_builtin_gadgets`. If it needs
something new from the operating system, add a trait to `ports` and
implement it in the app's adapters, as
`crates/torchsnap-app/src/adapters/clipboard.rs` does for the clipboard.

## Tests

`just test-unit torchsnap-builtin-gadgets` runs the crate's tests, which
are all unit tests. They give the gadgets fake ports instead of the
operating system. The `test-support` feature adds
`ClipboardGadget::seeded`, a clipboard gadget over a history the test
wrote.

## Further reading

- `src/ports/mod.rs` lists what the gadgets need from the operating
  system.
- `src/clipboard/mod.rs` describes how the clipboard manager is built
  and how it starts and stops.

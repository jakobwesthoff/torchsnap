# torchsnap-gadget-services

This crate holds what the host gives a gadget: the contract between host
and gadgets, the capabilities a manifest can grant, where a gadget's files
come from, and the image and network services behind the capabilities.
The gadgets build on it through `torchsnap-gadget-runtime`.

The crate isn't only for gadgets, though. The app gives the host what
it needs from the operating system, through traits defined here, and it
shows what gadgets answer, in the launcher and in Settings. The
installer reads a gadget's archive and checks its permissions with the
rules from here as well.

You'll end up here when you change what a gadget may do, what the host
and a gadget say to each other, or how a gadget's files are read.

## How it fits together

`host_api` is the contract, and it runs both ways. The host holds
every gadget through the `Gadget` trait, which the runtime's bridge
implements for a WASM component. The host in turn needs a few things
from the program it runs in, such as opening a URL or quitting. It asks
the operating system through the `SystemServices` trait and the app's
windows and launcher through `ShellServices`. The app implements the first
over `torchsnap-platform` and the second mostly with its own windows. The
module also defines what a search returns, the views a gadget shows, the
frecency store that ranks entries, and the notes about gadget problems that
Settings shows.

`gadget_source` is where a gadget's files come from. `ArchiveSource`
reads a `.torchsnap` archive, and `DirectorySource` reads a plain
directory, so you don't have to pack a gadget on every change during
development. `path_safety` checks that a path a gadget names stays inside
its root.

`caps` holds the capabilities. A capability is a type that holds both
its implementation and its permission rules, which come from the
gadget's manifest. The check happens inside the capability, so a caller
never checks a permission first. `ProvisionedCaps` bundles the
capabilities of one gadget and holds only the ones the gadget asked for.

The command capability shows how this works. A manifest lists the
programs its gadget may run and the arguments it may pass. Before
`CommandCap` starts a process, `argv_matcher` in `gadget_source` finds
the one rule that allows this program with these arguments. When it
finds none, `CommandCap` refuses, and the error's `guest_message()` is
the text the WASM runtime hands the gadget as the error of its call. The
errors of most other capabilities have a `guest_message()` as well.

`images` decodes pictures from gadgets and websites on a pool of threads
of its own. A hostile picture can keep a decoder busy for a very long
time, and this way it never holds a thread that a gadget call needs. The
module also keeps a cache of icons on disk. A gadget with the
`app-icons` permission gets the icon of an installed application from
it. Only the operating system knows where an application lives and what
its icon looks like, so the cache asks through the `AppLookup` trait,
and the app implements it over `torchsnap-platform`.

`images` also reads and writes pictures for gadgets. `info` tells what a
picture's file says, such as its size, without decoding its pixels.
`transform` writes a picture in another format or a smaller size, and checks
its size against limits before it decodes anything.

`clipboard_watch` tells gadgets of each copy the user makes. It watches the
clipboard once and passes every copy on to the gadgets that subscribed.
[docs/gadget-host.md](../../docs/gadget-host.md#watching-the-clipboard) explains
how a copy reaches them.

`network` holds an HTTP client with a synchronous API over `reqwest`. It
refuses private addresses unless the gadget's grant names them, and the
check holds for the address the connection really goes to. A gadget with
the `website-metadata` permission asks the website metadata service for
the title, description and favicon of a website. The service fetches
them with this client, never from a private address, and caches them for all
gadgets.

## Making a change

To change what a capability allows, find its type in `src/caps/`. The
permission rules come from the manifest, whose schema lives in
`torchsnap-gadget-manifest`.

To add a capability, write its type in `src/caps/`, add a field to
`ProvisionedCaps` and a variant to `CapRequest`. The host builds it in
`build_provisioned_caps` of `torchsnap-gadget-host`, and a gadget
reaches it through a host import in `torchsnap-gadget-runtime`.

To change the contract with the gadgets, start in `src/host_api/`.
The bridge of `torchsnap-gadget-runtime` implements it for every gadget,
and tests implement it for their fakes, so expect a change there to
reach several crates.

## Tests

`just test-unit torchsnap-gadget-services` runs the crate's tests, which
are all unit tests. Many crates build on this one, so it's worth running
`just test-affected torchsnap-gadget-services` before you hand in a
change. It runs the tests of this crate and of every crate that depends
on it.

The `test-support` feature adds test helpers for the tests of those
crates. The ones you'll use most are `host_api::host::testing::RecordingHost`,
a fake of both service traits that records what the code asked for, and
`gadget_source::test_helpers`, which builds manifests and `.torchsnap`
archives. The feature's comment in `Cargo.toml` lists the rest.

## Further reading

- `src/host_api/gadget_contract.rs` describes the trait the host
  drives a gadget through, and how a search asks it for results.
- `src/network/destination.rs` explains how the address check holds
  when a name resolves differently from one lookup to the next.

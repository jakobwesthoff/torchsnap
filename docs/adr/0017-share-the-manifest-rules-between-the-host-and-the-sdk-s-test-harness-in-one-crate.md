# 17. Share the manifest rules between the host and the SDK's test harness in one crate

Date: 2026-03-27

## Status

Accepted

## Context

Every gadget has a file `manifest.toml`. It names the gadget, declares its
settings and its settings page, and lists what the gadget may do on the
system. When the host, the part of Torchsnap that runs the gadgets, loads a
gadget, it checks this file and refuses the gadget if something in it is
wrong.

The gadget SDK has a test harness, with which authors test a gadget without
starting Torchsnap. The harness reads the same manifest, for example to
start the gadget with its default settings. If it read the file by rules of
its own, a gadget could pass all its tests with a manifest that the host
then refuses, such as one with a broken settings page or a path that leads
out of the gadget.

## Decision

**One crate holds all rules for the manifest, and everything that reads a
manifest uses it.** This crate is `torchsnap-gadget-manifest` in
`gadgets/gadget-manifest/`. It has the types for the file's content, the
function `Manifest::parse` with every check it runs, and the errors with
their texts. The host and the harness both call `Manifest::parse`.

**A refused manifest fails a gadget's tests with the host's words.** The
error starts with the line that Torchsnap shows on the Gadgets page of its
settings for the same mistake. The harness also takes the gadget's
permissions from the parsed manifest, so they have the form in which the
host compares them.

**The crate uses no code of the host**, as the SDK uses it too. The only
other crate of Torchsnap that it depends on is `torchsnap-link`, the rule for
links that the settings page of a gadget has to follow as well (ADR 85). The
architecture test checks this. A gadget itself does not need the rules while
it runs, so the crate is empty when it is built for WebAssembly.

**The host's crates import it by its own name.** A type of the manifest
comes from `torchsnap-gadget-manifest` and not from the crate that runs the
gadgets, since ADR 77 wants no crate that only passes on the types of
another. `torchsnap-base` is the exception: it passes on the few parts that
every crate uses through it, such as the model of a settings page.

What only the host does with a manifest stays in the host, for example
turning the declared permissions into access to the system.

## Consequences

- A new rule for the manifest goes into this crate. A check that is written
  in the host instead does not show up in a gadget's tests.
- The harness can't find what the host checks only after the parse. Whether
  the compiled WASM file is there, for example, shows when Torchsnap loads
  the gadget.
- A crate that uses a type of the manifest depends on
  `torchsnap-gadget-manifest` directly.

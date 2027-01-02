# 147. Compile gadget components in a helper process

Date: 2026-12-09

## Status

Accepted

## Context

A gadget comes as WebAssembly, and Torchsnap compiles it to machine code
before it runs for the first time (ADR 33). The code goes into a file, so
this work comes up rarely: at the first start, after an update, or when the
user installs a gadget.

The compiler needs a lot of memory for it. When it ran inside Torchsnap,
that memory stayed with the process until Torchsnap was quit. After a start
that compiled all bundled gadgets, Torchsnap held about 200 MB on Linux, and
60 MB after one that found the files. On a Mac the difference was up to 64
MB. An app that runs all day should not keep that much for work that takes
seconds.

## Decision

**Every compile runs in a helper process of its own.** The compile helper is
one kind of helper process (ADR 146). It gets the WebAssembly, sends back the
machine code and ends, and its memory goes with it. Torchsnap writes the
code to the cache file as it arrives, so it never holds all of it in memory
either.

**At most four gadgets compile at the same time,** and fewer on a machine
with fewer processor cores. Each helper needs the compiler's memory once
more, so the limit keeps the sum small on a machine with many cores.

**Torchsnap never compiles by itself.** When the helper is missing or does
not start, the installation is broken. The app has no second way to compile
for that case, it reports the fault. The gadget fails to start, and Settings
asks the user to install Torchsnap again. A gadget also fails to start, with
the reason, when its compile fails, crashes or takes longer than 120
seconds.

**App and helper check that they fit together.** They share one
configuration of wasmtime, the library that compiles and runs the gadgets.
The helper reports a hash of wasmtime's version and settings when it starts.
Torchsnap refuses a helper with another hash, as it could not load that
helper's machine code.

## Consequences

- The helper contains wasmtime and the compiler a second time. This adds
  13.9 MB to the installed app on a Mac and 19 MB on Linux.
- The helper never runs the code it makes, so it needs none of the
  entitlements that the app has on macOS (ADR 33).
- In a debug build, gadgets compile only when the helper was built together
  with the app. `just start` does that, and a plain `cargo run` does not.

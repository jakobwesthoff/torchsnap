# 112. Bound the memory of a gadget and the data one call hands over

Date: 2026-11-20

## Status

Accepted

## Context

A gadget is a WebAssembly component that runs inside the process of
Torchsnap. It asks for memory as it needs it, and without a limit it could
take all that the computer has. A gadget with a fault would then slow down
or end everything else, Torchsnap included.

A gadget also causes the host to use memory. The host is the part of
Torchsnap that runs the gadgets, and it can't work with data inside the
gadget's memory. When a gadget returns the results of a search or calls a
function of the host, the host copies the texts and lists out first. Each
copy takes memory of the host.

## Decision

**All memory of a gadget together may take 256 MiB.** A component can have
several memories, and it has tables, which hold references to functions, for
example. The limit of Wasmtime, the library that runs the gadgets, holds for
each memory alone. A gadget with several memories could use it several times
over. So the host counts all of them against one limit itself.

When the limit is reached, the gadget gets no more memory. Code in Rust then
aborts, which counts as a crash of the gadget (ADR 186), and the message
names the memory limit.

**A gadget may have at most 128 instances, 16 memories and 16 tables.** An
instance is a loaded part of a component. A normal gadget has a handful of
each. A harmful one could declare thousands, and then it does not start.

**One call may hand over at most 48 MiB.** This holds for the arguments of
one call to the host, and for the result of one call into the gadget.
Wasmtime counts while it copies and stops the call at the limit, which is a
crash as well.

**Larger content stays in the host.** A gadget gets a handle to it, a blob,
and reads it in parts (ADR 187). So a gadget can work with a picture that is
larger than its memory. It reads a large file in parts as well (ADR 142).

## Consequences

- Memory that the host needs on behalf of a gadget has limits of its own.
  They are in ADR 119 for the gadget's database, in ADR 187 for blobs and in
  ADR 204 for pictures.
- A function of the host that takes or returns large content has to use
  blobs.
- The limits are first values and were not measured with real gadgets. They
  are in `crates/torchsnap-gadget-runtime/src/runtime/limits.rs`.

# 113. Load the compile cache without checking who wrote it

Date: 2026-12-29

## Status

Accepted

Amends [17. Compile gadgets with Cranelift into a file-backed cache and instantiate them only while enabled](0017-compile-gadgets-with-cranelift-into-a-file-backed-cache-and-instantiate-them-only-while-enabled.md)

## Context

Torchsnap compiles a gadget from WebAssembly to machine code once and keeps the
result in a file of its compile cache (ADR 17). Later starts load that file with
`Component::deserialize_file` of wasmtime, the library that runs the gadgets.
wasmtime trusts the bytes it gets there. A file that someone crafted would run
its code inside Torchsnap, outside the gadget's sandbox. The name of the file is
no secret, as it follows from the gadget's code and the wasmtime in use.

The cache lies in the user's own cache directory, so another program can write
there when it runs as the user. A gadget can't write there by itself: its file
access only reads, and its database stays in its own directory. It reaches the
cache only through a program that `[[permissions.command]]` grants and that
writes files by its own means. The install review shows that grant, and the
program runs outside the sandbox with the user's rights (ADR 21).

A program with these rights can also change the user's autostart entries or the
configuration of their shell, and so run code without Torchsnap.

Two protections were considered. A checksum with a secret key helps only when
the program can't read the key. On macOS the keychain can bind a key to the
signed app. On Linux the fallback is a file the same program can read.
Compiling at each start needs no cache, but adds about one second to a start on
the Mac and 2.8 seconds on Linux for the bundled gadgets, and the compiled code
stays in memory that the system can't page out.

## Decision

Torchsnap loads the compile cache without checking who wrote it. Whoever can
write there already runs code as the user, so a check would protect little.

## Consequences

- The compile cache is as trusted as the rest of the user's own files.
- A way for a gadget to write files outside its own directory, without a granted
  program, would break the reasoning above. It needs a look at the compile
  cache before it is added.

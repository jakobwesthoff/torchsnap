# 33. Compile gadgets with Cranelift into a file-backed cache

Date: 2026-04-11

## Status

Accepted

## Context

A gadget comes as WebAssembly, a code format that no processor runs by
itself. Before Torchsnap can run a gadget, wasmtime, the library for that,
has to compile the WebAssembly to machine code. wasmtime has two compilers.
Cranelift takes its time and makes fast code. Winch is done sooner, and its
code is slower.

The machine code of the gadgets takes many megabytes. If it lay in
Torchsnap's own memory, the system could not take that memory back, even
for a gadget that nobody uses right now. wasmtime can also write the code to
a file and map that file into memory. The system then loads only the parts
that run, and takes them back when memory gets short.

On macOS such a file meets a restriction. An app that Apple notarizes runs
under the hardened runtime, which refuses to run code that is not signed.
The compiled files are made on the user's Mac and have no signature.

## Decision

**A gadget is compiled once into a file, and Torchsnap maps that file.** The
file lies in Torchsnap's cache directory (ADR 148). Its name is made of two
hashes, one of the gadget's WebAssembly and one of wasmtime's version and
settings. So when the gadget or wasmtime changes, there is no file with the
new name, and the gadget is compiled again. Old files of a gadget are
removed when it is loaded. A file that can't be loaded is replaced by a new
compile.

**Cranelift compiles.** With it the emoji picker answered a search 1.3 times
faster than with Winch on Linux, and more than twice as fast on a Mac. The
price is paid once per gadget: compiling all bundled gadgets took 1.05
seconds instead of 0.23 on the Mac, and 2.8 instead of 0.5 on Linux.
Cranelift also needs more memory while it works, but that memory belongs to
a helper process that ends after the compile (ADR 147).

**The app gets two entitlements to map the files on macOS.** Entitlements
are exceptions from the hardened runtime that are signed into the app. Both
are needed:

- Without `com.apple.security.cs.disable-library-validation`, macOS refuses
  to map the file.
- Without `com.apple.security.cs.allow-unsigned-executable-memory`, macOS
  ends Torchsnap as soon as it runs the mapped code.

Reading the file into memory, in place of mapping it, would need only the
second one. We rejected that, as the code would then lie in Torchsnap's own
memory again.

## Consequences

- The first start takes longer, as every enabled gadget is compiled. So does
  the first start after an update that brings new gadgets or a new wasmtime.
- `disable-library-validation` also lets Torchsnap load other native code
  that neither Apple nor we have signed.
- A signed build that lacks one of the entitlements can't run any gadget.
  `tools/verify-bundle` checks both.
- The settings of wasmtime are in one place, `engine_config()` in the crate
  `torchsnap-helper-compile`. They have to keep the wide-arithmetic
  instructions of WebAssembly on, as Torchsnap has promised gadgets that
  they may use them.

# 184. Load the compile cache without checking who wrote it

Date: 2026-12-29

## Status

Accepted

## Context

Torchsnap compiles each gadget from WebAssembly to machine code once and
keeps the result in a file of its compile cache (ADR 33). Later starts load
that file with wasmtime, the library that runs the gadgets. wasmtime trusts
what it reads there. So a file that somebody has crafted would run its code
inside Torchsnap and outside the sandbox that holds a gadget.

The cache lies in the user's own cache directory. Any program that runs as
the user can write there, and the names of the files are no secret. They
follow from the gadget's code and from wasmtime.

A gadget cannot write there by itself. It can only read files, and its
database stays in its own directory. It reaches the cache only through a
program that its manifest lets it run, when that program writes files. The
review before an install shows this permission to the user. Such a program
runs outside the sandbox anyway, with the user's rights (ADR 44).

## Decision

**Torchsnap loads the compile cache without checking who wrote it.** Whoever
can write there already runs code as the user. Such a program can also
change what starts when the user logs in, or the configuration of their
shell. So a check of the cache would protect little.

We rejected two ways to protect it:

- **A checksum with a secret key.** It helps only when the other program
  can't read the key. On macOS, the keychain can tie a key to the signed
  app. On Linux, the key would at worst lie in a file that the same program
  can read.
- **Compiling at each start, without a cache.** With the bundled gadgets
  this adds about one second to a start on a Mac and 2.8 seconds on Linux.
  The compiled code would also lie in memory that the system can't take
  back.

## Consequences

- The compile cache is as trustworthy as the user's other files, and no
  more.
- The reasoning holds only as long as a gadget needs a permitted program to
  write outside its own directory. Before another way is added, this
  decision needs a new look.

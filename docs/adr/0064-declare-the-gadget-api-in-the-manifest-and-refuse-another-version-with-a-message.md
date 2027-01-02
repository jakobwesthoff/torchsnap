# 64. Declare the gadget API in the manifest and refuse another version with a message

Date: 2026-09-25

## Status

Accepted

## Context

A gadget is a WebAssembly component that was built against one version of
the gadget API, the functions with which a gadget and Torchsnap call each
other. Before 1.0, a gadget runs only when Torchsnap has the same version
(ADR 63). So an update of Torchsnap can stop a gadget that the user has
installed, and a new gadget can be too new for an older Torchsnap.

When that happens, wasmtime, the library that runs the gadgets, can't
connect the two. It fails with an error that an import has no matching
implementation in the linker. That does not tell a user what to do.

## Decision

**The manifest of a gadget says which gadget API it was built for.** The
manifest is the file that describes the gadget. Its key `api` in the table
`[gadget]` is required, such as `api = "0.20"`. An author does not have to
write it: `cargo torchsnap build` takes the version from the SDK that the
gadget uses.

**Torchsnap compares this version with its own before it runs any code of
the gadget.** It does so at two places. When a gadget starts, another
version fails the start, and Settings show the message under the gadget's
switch. When the user installs a gadget, the review before the installation
refuses it with the same message.

**The message says what the user can do.** For a gadget called Hello:

- If it is too old: "Hello was made for an older version of Torchsnap.
  Install an updated version of the gadget."
- If it is too new: "Hello needs a newer version of Torchsnap. Update
  Torchsnap."

The version numbers go to the log, for the author of the gadget.

**Torchsnap reads `api` before the rest of the manifest.** A gadget for
another version can describe its settings page in a way that this Torchsnap
does not know. The user then gets the message above, and not an error about
the settings page.

**Only the manifest counts.** Torchsnap does not look for the version in the
names of the component's imports or in an error of wasmtime. The error is
the text of another library and changes whenever that library words it
differently.

## Consequences

- An archive that was packed by hand without `api` does not load. The error
  names the key and says that `cargo torchsnap build` writes it.
- A manifest can contradict its component: it names the right version, but
  the component was built for another one. Then the user still gets the
  error of wasmtime.

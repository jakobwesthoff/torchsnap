# 66. Load a gadget only when every import is known and granted

Date: 2026-09-25

## Status

Accepted

## Context

A gadget is a WebAssembly component. It reaches the services of Torchsnap
only through functions that Torchsnap offers, sorted into interfaces such as
`clipboard` or `http`. The compiled gadget lists each interface it uses as
an import.

What a gadget may use, its manifest declares as a permission, and the user
sees the permissions before the installation. A gadget that imports
`clipboard` without the permission must not get it. So the imports and the
permissions have to be compared.

If that comparison looks only for imports that it knows to be restricted,
one that it does not know slips through. An example is an interface from a
new package that nobody has added to the check.

## Decision

**Torchsnap judges every import of a gadget before any code of it runs, and
refuses what it does not know.** The check runs each time a gadget starts.
Each import falls into one of three groups:

- **Open to every gadget.** These interfaces give access to nothing that
  belongs to the user or to another gadget. Examples are `logging`,
  `assets`, which reads the gadget's own files, and `settings`, which reads
  its own settings.
- **Needs a permission.** Every other service of Torchsnap belongs here,
  such as `clipboard`, `filesystem` or `http`. The manifest has to grant it.
- **Unknown.** Torchsnap refuses the gadget. This holds also for names that
  only look like one of Torchsnap's.

Imports that start with `wasi:` are left out of this check. They belong to
WASI, the standard interface between WebAssembly and a system, and another
part of Torchsnap answers them.

The check looks at the name of an import and not at its version. The
manifest alone says whether a gadget was built for this version of Torchsnap
(ADR 64).

## Consequences

- A gadget with a missing permission does not start, even if it would never
  call the function. The error names the interfaces.
- The code behind a restricted interface relies on this check. It panics
  when it is called for a gadget without the permission.
- Whoever adds an interface enters it in
  `crates/torchsnap-gadget-runtime/src/interface_gate.rs`, as open or as
  restricted. Until then a test fails, and a gadget that imports it is
  refused.

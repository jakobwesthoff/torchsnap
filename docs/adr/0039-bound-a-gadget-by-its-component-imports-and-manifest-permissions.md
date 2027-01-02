# 39. Bound a gadget by its component imports and manifest permissions

Date: 2026-04-17

## Status

Accepted

## Context

A gadget is a plugin for Torchsnap, and anyone can write one. A user can
download it as a `.torchsnap` archive from anywhere on the internet and
install it (ADR 36). So the question is what stops a malicious gadget from
doing damage.

The code of a gadget is a WebAssembly component. It does not run as a
program of its own. The host, the part of Torchsnap that runs the gadgets,
executes it inside the WebAssembly runtime wasmtime. Such a component can't
reach files, the network or other programs by itself. It can only call the
functions that the host offers it, which are called its imports.

## Decision

Two things bound what a gadget can reach: the imports that the host offers,
and the permissions in the gadget's manifest, the file in its archive that
describes it.

**Imports.** The host offers its functions in groups, called interfaces,
such as `http` for web requests or `filesystem` for reading files. What no
interface offers, no gadget can do. WebAssembly programs also have a
standard interface to the system, WASI. Through it, the host gives a gadget
no files, no network and no environment variables.

**Permissions.** An interface that reaches outside the gadget needs a
permission in the manifest, such as `[permissions.http]`. The host does not
start a gadget that imports such an interface without its permission
(ADR 66). The user sees every permission of a gadget before it is installed
(ADR 36). An interface without a permission works only on what the gadget
already has, such as its own settings, or tells it a basic fact, such as the
system it runs on.

The clipboard shows how the two work together. A gadget that may write it
still can't read it. Only one interface gives a gadget what the user copies,
`clipboard-watch`, and it has a permission of its own (ADR 191).

## Consequences

- A new interface gives gadgets a new kind of access. Adding one is
  therefore a decision of its own.
- Every interface of the host needs a permission until it is listed as free
  of one, in `interface_gate.rs` in `crates/torchsnap-gadget-runtime/`.
- The sandbox bounds the gadget's own code. A program that the gadget may
  start runs outside of it, with the rights of the user (ADR 44). `pbpaste`,
  for example, reads the clipboard without the permission for it.

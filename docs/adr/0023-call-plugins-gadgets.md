# 23. Call plugins gadgets

Date: 2026-05-05

## Status

Accepted

## Context

The public brand of Torchsnap calls its extensions "Gadgets". The code and the
decision records used "plugin", which split the terminology between the product
and the implementation. Torchsnap was the only consumer of its own APIs when
the name changed, so a straight rename needed no deprecation period.

## Decision

"Gadget" is the one term for an extension in documentation, symbols, the
public API, the repository layout and tooling. The manifest file is still
`manifest.toml`, and its table is `[gadget]`. The archive extension
`.torchsnap` is a product name and does not change. The Rust macro that
defines a gadget is `define_gadget!`, and the WIT packages are
`torchsnap:gadget` and `torchsnap:host`. Settings keys use the prefixes
`gadgets.<id>.` and `enabled.<id>`.

"Plugin" survives only in the names of third-party dependencies that use it.

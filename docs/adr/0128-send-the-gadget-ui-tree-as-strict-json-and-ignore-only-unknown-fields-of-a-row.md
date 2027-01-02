# 128. Send the gadget UI tree as strict JSON and ignore only unknown fields of a row

Date: 2026-11-25

## Status

Accepted

## Context

A gadget describes what it shows as data, and the host, the part of
Torchsnap that runs the gadgets, draws it. This data is a tree of elements
for a view (ADR 83), or a list of rows for a search answer and for the
gadget's catalog (ADR 120).

Gadgets and host talk through an interface written in WIT, the description
language of WebAssembly components. A tree could be declared there as well,
with a type for each kind of element. But wasmtime, which runs the gadgets,
compares such a type in every detail when it loads one. A new kind of
element would then lock out every gadget built before it.

The gadget's code is untrusted (ADR 39). So the host has to expect that the
data is wrong, or made to do harm.

## Decision

**The tree crosses the interface as JSON in a string.** For WIT it is only
text, so a new kind of element doesn't change the interface.

**The Rust types are the description of the format.** There is one type per
element. The SDK writes the JSON with the same types the host reads it with,
so no separate list of kinds and fields has to be kept equal. An element is
an object with its kind as the only key:

```json
{ "text": { "text": "Hello", "size": "base" } }
```

**The host reads strictly and repairs nothing.** It refuses the whole tree
for an unknown kind, an unknown field, a missing field or a value that
doesn't fit. The gadget's console names the place in the tree and the
reason, so the author can fix the mistake where it is made.

**Only a row of a search answer or of the catalog may have a field the host
doesn't know.** The host ignores it. A gadget can run in a later Torchsnap
than the one it was built for. When that one has dropped a field of a row,
the gadget still sends it, and would otherwise lose all its rows.

The actions of a row stay strict. An action can be marked as destructive,
and the user can have Torchsnap ask before it runs such an action (ADR 9).
If a misspelt mark were ignored, that question would be missing.

**The host limits the text before it builds anything from it.** It first
looks at the length of the text. Then it reads through it once and only
counts the objects and list elements, without keeping them. Only a text that
stays within the limits (ADR 181) is turned into a tree. So a hostile text
can't make the host use a lot of memory.

## Consequences

- A new field of an element needs a default value. Without one, the host
  refuses the trees of all gadgets built before it.
- An element or one of its fields can't be removed while Torchsnap still
  loads gadgets that were built with it (ADR 63). No test checks this.
- The types can't use serde's `flatten`. With it, serde keeps every key it
  doesn't know, and the count before the decoding does not limit that. The
  architecture test checks this.
- An element that gets more objects inside it can go past what the count
  allows per element. A test in `gadgets/gadget-ui-host/` fails then, and
  the number in `decode.rs` has to be raised.
- When a gadget misspells a field of a row, nobody notices. This can't
  happen with the Rust SDK, as it writes the fields from its own types.

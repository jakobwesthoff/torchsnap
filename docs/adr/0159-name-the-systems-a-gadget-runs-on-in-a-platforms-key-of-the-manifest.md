# 159. Name the systems a gadget runs on in a platforms key of the manifest

Date: 2026-12-11

## Status

Accepted

## Context

Torchsnap runs on macOS and on Linux, and so do most gadgets, the extensions
that add searches and tools to it. Some work on one system only. The Awake
gadget, for example, keeps the computer awake by driving the app
Amphetamine, which exists only for macOS.

On Linux, such a gadget would be of no use. It should show up neither in the
launcher nor in the settings there. For that, Torchsnap has to know which
systems a gadget runs on.

## Decision

**A gadget names its systems in its manifest.** The manifest is the file
`manifest.toml` that describes the gadget. Its table `[gadget]` takes the
key `platforms`, a list that can hold `"macos"` and `"linux"`. Awake has:

```toml
platforms = ["macos"]
```

A gadget without the key runs on every system. An empty list is refused when
the manifest is read. It would mean a gadget that runs nowhere, which can
only be a mistake. A name that Torchsnap does not know is refused as well.

**On a system that is not in the list, the gadget is left out.**

- When Torchsnap loads its gadgets, it skips this one. That is no failure,
  so the settings show nothing. A line in the developer console says why the
  gadget is missing.
- When a user wants to install the gadget, the review (ADR 36) refuses it,
  with a sentence such as "This gadget runs on macOS only."

The name and the id of a skipped gadget that ships with Torchsnap stay
reserved. No other gadget can take its place.

## Consequences

An author whose gadget needs something that only one system has adds the
key. Without it, the gadget loads on every system.

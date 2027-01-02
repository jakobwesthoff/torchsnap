# 121. Take search prefixes from gadget code and let one gadget own each

Date: 2026-11-21

## Status

Accepted

## Context

With a prefix, the user turns to one gadget only. Behind `=`, for example,
the calculator opens its view (ADR 6). A prefix can also lead to the search
of a gadget, and then no other gadget answers (ADR 15).

The host, the part of Torchsnap that runs the gadgets, needs to know which
prefixes a gadget has. They could stand in its manifest or in its code.
Gadgets also come from different authors, so two of them can want the same
prefix. The user then needs a rule that always picks the same one.

## Decision

A gadget names its prefixes in its code. The prefixes for its search are in
`Gadget::PREFIXES`, and each view has its own in `PREFIX`. The host asks for
them when it starts the gadget. The manifest holds neither prefixes nor the
title of a view. One that lists search prefixes is refused with a message
that says where they belong.

**One running gadget owns a prefix.** When two want the same one, search or
view alike, a gadget that ships with Torchsnap wins. Between two others, the
one that started first wins. When Torchsnap starts, this is the order in
which it loaded them, and a gadget that the user turns on later comes last.
The one that loses keeps its other prefixes. The settings page of a gadget
lists its prefixes and says which of them another gadget owns.

**The prefixes of the gadgets that ship with Torchsnap are reserved.** No
other gadget may claim a longer one that starts with them, such as `=x`. As
the longest prefix wins, it would take queries away from the calculator. The
host does this check even when the gadget in question is turned off. For
this it needs to know the prefixes without running the gadget, so
`gadgets/bundled.toml` lists them in the table `[prefixes]`.

**A gadget can answer behind its prefixes only.** It sets `root = false` in
the table `[query]` of its manifest. The host then does not ask it when the
user types without a prefix, and does not wait for it. Without the key, the
host asks the gadget on every key press.

## Consequences

- A new prefix of a gadget that ships with Torchsnap goes into its code and
  into `bundled.toml`. Its tests fail when the two differ.
- Another gadget that claims a reserved prefix runs its start before the
  host refuses it, as the host learns the prefixes only then.
- A gadget with `root = false` shows nothing for a query without its prefix,
  whatever its code would answer.

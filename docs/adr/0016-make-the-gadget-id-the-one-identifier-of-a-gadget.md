# 16. Make the gadget id the one identifier of a gadget

Date: 2026-03-27

## Status

Accepted

## Context

A gadget is an extension that adds a search or a tool of its own to
Torchsnap, such as the calculator. Each one comes with a file
`manifest.toml` that describes it. The manifest gives the gadget a name
for the user to read and an id for the program, such as
`app-torchsnap-calculator`.

The host, the part of Torchsnap that runs the gadgets, keeps a lot for each
of them: its settings, its database and its compiled code, for example. The
launcher also has to know which gadget a search result came from, so that an
action on the result reaches that gadget. All these places need a name for
the gadget.

## Decision

**Every part of Torchsnap names a gadget by the id from its manifest.**
There is no second identifier, and a gadget can't bring one of its own. So
the id is found in all of these places:

- a search result carries it as its source, and an action goes to the gadget
  it names;
- the gadget's settings have the keys `gadgets.<id>.*`, and its on/off
  switch has `enabled.<id>`;
- its data is in the directory `gadget-home/<id>/`;
- its compiled code is in `compile-cache/<id>/` in the app's cache
  directory;
- an installed gadget is the file `gadgets/<id>.torchsnap`.

Only one gadget runs under an id. When the host finds a second one with the
same id, it skips it (ADR 35).

**An id consists of lowercase letters, digits and hyphens**, and has no
hyphen at either end. Several hyphens in a row are allowed. A dot is
refused, so authors write the domain at the start of an id with hyphens:
`app-torchsnap-calculator` is the calculator of `torchsnap.app`.

When the host refuses an id, the message names the one the author most
likely meant. For `app.calc` it suggests `app-calc`, and for `plügin` it
suggests `plugin`.

**The names inside a gadget follow the same rule.** These are the ids of its
global shortcuts, the ids of the items on its settings page, and the names
of its views, the pages it shows in the launcher. Two items of one settings
page can't have the same id.

## Consequences

A gadget that changes its id starts without its settings and its data, as
both stay under the old id. Torchsnap moves them only for gadgets of its own
that it has renamed (ADR 163).

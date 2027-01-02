# 51. Call plugins gadgets

Date: 2026-05-05

## Status

Accepted

## Context

Torchsnap can be extended. The calculator and the clipboard history, for
example, are extensions, and users can install more. To its users, Torchsnap
calls them "gadgets".

Its code and its decision records called the same thing a "plugin". So the
product and its implementation had two words for one thing.

When this came up, only Torchsnap itself used its interfaces for extensions.
So the name could change everywhere at once, without a time in which both
names work.

## Decision

**"Gadget" is the one word for an extension.** It is used in the
documentation, in the code, in the public API, in the folders of the
repository and in the tools. Some names that follow from it:

- the table `[gadget]` in a gadget's manifest, the file `manifest.toml` that
  describes it;
- the macro `define_gadget!`, with which the code of a gadget defines it;
- the packages `torchsnap:gadget` and `torchsnap:host`, which define the
  calls between a gadget and Torchsnap;
- the settings keys `gadgets.<id>.*` and `enabled.<id>`.

Gadgets are installed from files with the extension `.torchsnap`. That is a
product name and stays as it is.

## Consequences

New code and new texts say "gadget". In two places the word "plugin" still
appears:

- in the names of other projects that use it, such as `tauri-plugin-updater`;
- where the documentation or the website explains to a new reader what a
  gadget is, as in "Gadgets are the plugins that power everything Torchsnap
  can do".

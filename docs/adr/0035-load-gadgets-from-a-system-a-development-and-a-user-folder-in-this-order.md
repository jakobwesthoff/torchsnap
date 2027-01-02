# 35. Load gadgets from a system, a development and a user folder, in this order

Date: 2026-04-17

## Status

Accepted

## Context

Torchsnap gets its features from gadgets, extensions such as the calculator
or the clipboard history. A chosen set of them ships inside the app, so that
the first start already has what users expect of a launcher. Users can add
more, as files with the extension `.torchsnap` that they have downloaded.
Such a file is a zip archive with everything that belongs to the gadget.

Whoever works on a gadget in Torchsnap's repository needs a third way. The
gadget should load from the checkout as it was built last.

So the same gadget can exist in more than one place, and Torchsnap needs a
rule for which one counts.

## Decision

**At start, Torchsnap looks for gadgets in three folders, in this order:**

1. The system folder has the gadgets that ship with the app. It is
   `gadgets/` in the resources of the installed app.
2. The development folder is `gadgets/` in the checkout that the app was
   built from. Only debug builds look there. The code for it does not exist
   in a release.
3. The user folder is `gadgets/` in the app's data directory. What a user
   installs goes there.

**The first folder that has a gadget id owns it.** The id names a gadget in
all of Torchsnap (ADR 16). Another gadget with the same id in a later folder
is skipped with a warning in the developer console. The order also holds
when the first one fails to load or to start: Settings then shows the
failure, and the later one does not take its place. Only a gadget that
Torchsnap can't open, for example because of a broken manifest, or whose id
or name it does not allow, leaves its id free.

**The ids of the gadgets that ship with the app are reserved.** A gadget in
the user folder can't have one of them, even when the shipped gadget is
missing. Its id decides which settings and which database a gadget gets, so
it would run on the data of the shipped one.

**A gadget can be an archive or a plain folder with the same content.** When
both lie side by side under one name, the archive loads. In the development
folder it is the other way round, because there the gadget's folder is the
working copy, and an archive beside it can be older.

**These folders have the code of gadgets only.** What a gadget stores while
it runs is in `gadget-home/` instead (ADR 16). Installing and uninstalling
therefore has to change nothing but the user folder, apart from clearing up
after an uninstall (ADR 37).

## Consequences

`gadgets/bundled.toml` lists the gadgets that ship with the app. A gadget
that is not listed there is in no release, even if its code is in the
repository. In a debug build it still loads from the checkout.

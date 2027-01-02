# 36. Install every gadget archive through one queue with a review

Date: 2026-04-17

## Status

Accepted

## Context

Besides the gadgets that ship with Torchsnap, users can install others. Such
a gadget comes as a file with the extension `.torchsnap`, a zip archive that
anyone can build and pass on.

The file reaches Torchsnap in several ways. The user picks it on the Gadgets
page of the settings or drops it there, opens it in the file manager, or
names it on the command line.

A gadget can ask for a lot. It may want to run programs, talk to servers or
read files. So the user has to see what a gadget asks for before it is
installed, whichever way its file came in.

## Decision

**Every archive goes into one queue, and nothing is installed before the
user has confirmed it in a review.** All the ways above only put the file
into the queue. Torchsnap then opens the Gadgets page and shows the archives
there one after the other, in the order in which they arrived. The control
socket, through which other programs can drive Torchsnap (ADR 74), has no
way to install a gadget.

So that the file manager opens such a file with Torchsnap, the installed app
registers `.torchsnap` as a file type of its own.

**Torchsnap works on a copy of its own.** When an archive arrives, it is
copied into a folder in the app's cache directory. The checks, the review
and the install all use this copy. So a file that changes during the review
can't bring in anything the user has not seen. An archive of more than
16 MiB is refused. So is a file that is no valid zip archive or has no valid
manifest, before anything is installed.

**The review shows what the gadget is and what it may do.** It names the
gadget, its version and where the file is. On macOS it also shows where the
file was downloaded from, if the system has recorded that.

Every permission in the gadget's manifest is an entry of its own, for
example one for each server and one for each program it may run. The entries
are grouped by what they touch, such as the network or files. Permissions
that reach far, such as running programs or talking to any server, are
marked as a warning. The gadget can do no more than the review shows
(ADR 44).

**What the user confirms is what happens.** Between the review and the
click, another install can have changed the situation, so Torchsnap decides
once more at the click. If the result is no longer the one from the review,
it installs nothing.

If a version of the gadget is installed already, the archive replaces it
(ADR 38). The review then also says what changes.

## Consequences

- A new way to hand a file to Torchsnap has to go through the queue.
- A new permission needs an entry in the review, and a decision whether it
  is marked as a warning. Both are in
  `crates/torchsnap-install/src/review.rs`.

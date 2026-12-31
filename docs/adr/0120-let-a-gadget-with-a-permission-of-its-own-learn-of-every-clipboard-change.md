# 120. Let a gadget with a permission of its own learn of every clipboard change

Date: 2026-12-30

## Status

Accepted

Amends [19. Bound a gadget by its component imports and manifest permissions, guard its paths and defer signing](0019-bound-a-gadget-by-its-component-imports-and-manifest-permissions-guard-its-paths-and-defer-signing.md)

Amends [44. Run a gadget's calls on a lane and its async work in tasks](0044-run-a-gadget-s-calls-on-a-lane-and-its-async-work-in-tasks.md)

Amends [75. Watch and write the clipboard of macOS and Linux through one platform service](0075-watch-and-write-the-clipboard-of-macos-and-linux-through-one-platform-service.md)

Amends [77. Let gadgets open and copy only within 30 seconds of a user action](0077-let-gadgets-open-and-copy-only-within-30-seconds-of-a-user-action.md)

Amended by [122. Write the clipboard history as a WASM gadget that starts empty](0122-write-the-clipboard-history-as-a-wasm-gadget-that-starts-empty.md): the clipboard history itself is a WASM gadget that hears of copies through this watch.

Amended by [135. Keep a copied picture in the format its program wrote](0135-keep-a-copied-picture-in-the-format-its-program-wrote.md): a change names the format of its picture, which is the one the program wrote on Linux.

## Context

A clipboard history keeps what the user copies. As a gadget, it has to hear
of each copy and read its content. So far a gadget could write the clipboard
and nothing more: ADR 19 counts on no import reading it, so that a gadget
can't silently collect what the user copies. A copy can also be far larger
than a gadget's memory.

## Decision

**A subscription and an event.** A gadget lists `clipboard` among its
subscriptions, the second kind next to its timers (ADR 44). For each copy,
`update` gets the event `clipboard-changed`, which carries nothing. The
gadget takes the copy with `take-change` of the new interface
`clipboard-watch`. It holds the copy in each of its formats, every one as a
blob, a handle to bytes the host keeps (ADR 116). With it come two marks an
app can set, `transient` for short-lived content and `auto-generated` for
content the user did not copy, and the source app where that app names
itself. The event carries no user interaction.

**One watch and one queue for all.** For these gadgets the host keeps one
watch of the system's clipboard, open only while one of them subscribes. The
host keeps one queue of copies for the gadgets, and they share the bytes of a
copy.

**What never arrives.** Content that an app marks as secret (`concealed`),
as password managers can, and copies that Torchsnap or a gadget wrote with
the mark `own-write`, which keeps a write out of clipboard histories. No
permission lifts this.

**Bounds.** One copy holds at most 512 MiB, and a list of files at most 8
MiB. All waiting copies together hold at most 512 MiB: the oldest goes, and
the log names the gadgets that miss it. There is no limit on how many copies
wait. What a gadget took counts against its bound of 1 GiB of blobs.

**Settled with the call.** A copy waits for a gadget until the gadget takes
it, or until the call that got its event has returned. After that the gadget
can no longer take it. No time limit applies, but the bound above can remove
a copy earlier. When a subscription ends, the copies that still wait for it
go too.

**A note when the watch can't start.** The gadget runs on, hears of no copy,
and its settings page says why.

**Writing takes blobs too.** A gadget that keeps a large copy has to be able
to put it back on the clipboard. So `clipboard.write` takes the content of
each format as a blob. The SDK offers this one function for every write,
also for a plain text, as a short way for text alone would need one for each
of the other formats. It takes the place of the second function that ADR 75
kept.

**A permission of its own.** The manifest key `clipboard-watch = true` under
`[permissions]` grants the interface, and the install review warns that the
gadget reads everything you copy. Like dark mode (ADR 103), it has no 30
second rule: the gadget hears of copies at any time.

**Signing stays deferred.** ADR 19 asks again about signing when an import
widens a gadget's reach beyond what the permissions bound. This one is within
them: a permission grants it, the review shows it and the host refuses the
import without it. A gadget with a command rule for `pbpaste` could already
read copied text, so reading what the user copies is not a new kind of
reach. A signature says who built an archive, and with archives passed
from person to person there is nobody whose signature the user could weigh.

## Consequences

- A clipboard history can be a gadget.
- A gadget with this permission gets every password that no app marks as
  secret.
- A gadget with a command rule for `pbpaste`, `wl-paste`, `xclip` or `xsel`
  reads the clipboard without this permission, concealed content included.
  The install review names the program.
- A gadget with `clipboard` and `clipboard-watch` can replace a copy it has
  just read within 30 seconds of a use (ADR 77). The install review shows
  both permissions.
- A gadget that takes its copies slowly can lose some, and it can push out a
  copy that another gadget has not taken yet, as the bound is shared. An
  event can then find nothing.
- A crash loses the copies that waited for the gadget.
- A large copy that takes long to read is dropped when a newer one arrives
  first.
- On Linux, a format is lost when its app sends nothing for 10 seconds, or
  when the transfer takes too long: over 12 seconds through Xwayland, as on
  GNOME, and over 60 seconds elsewhere.
- A list of files is left out of its copy when one path is not UTF-8.
- A watch can end by itself. Then no gadget hears of copies until Torchsnap
  restarts, or until every subscriber has left and one comes back.

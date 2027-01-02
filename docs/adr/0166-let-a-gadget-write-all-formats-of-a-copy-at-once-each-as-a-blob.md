# 166. Let a gadget write all formats of a copy at once, each as a blob

Date: 2026-12-22

## Status

Accepted

## Context

Many gadgets put something on the clipboard, such as the calculator with
its result. Often this is a plain text, but a copy can be more than that.
An app can put the same content on the clipboard in several formats, for
example a text with and without its formatting. It can also add marks, for
example that the content is a password.

A gadget that keeps copies, such as the clipboard history (ADR 193), has to
be able to put a copy back as it was. It can be a picture that is larger
than the memory a gadget has.

## Decision

A gadget writes to the clipboard with one function, `write`. It hands over a
list of contents, each in another format, and the marks. All of them
together become one copy.

**Each content is a blob** (ADR 187). Its bytes stay in the host, the part
of Torchsnap that runs the gadgets, and the gadget has only a handle to
them. So it can write content that it never has in its memory.

**The gadget sets two marks.** `concealed` says that the content is secret,
as password managers do. `own-write` says that it is no new copy of the
user. The clipboard history sets it when it puts an old entry back. No
gadget hears of a copy with one of these marks (ADR 191).

**The host checks the list** before anything reaches the clipboard. It
refuses, for example, a format that is listed twice, or the path of a copied
file that is not absolute.

The SDK, the library that gadgets are written with, offers this function for
every write, also for a plain text. A short way for text alone would need
one for each of the other formats as well.

## Consequences

- The host does not check the paths of copied files against the gadget's
  file permissions. A gadget can put any absolute path on the clipboard.
- A write needs the permission `clipboard` and a user action in the last 30
  seconds (ADR 169).
- The marks help only where other programs respect them. Another clipboard
  manager can still keep what a gadget marked as secret.

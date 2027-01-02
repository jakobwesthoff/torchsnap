# 123. Draw images in a view from bytes the gadget sends or ships

Date: 2026-11-23

## Status

Accepted

## Context

A view of a gadget is a tree that the gadget sends and the host draws
(ADR 83). The host is the part of Torchsnap that runs the gadgets. The tree
can have pictures in it, for example a flag beside a word or the preview of
a chart that the gadget has made.

A tree is text, and a gadget sends a new one whenever its content changes. A
picture can have several megabytes and mostly stays the same. So it has to
be settled how its bytes reach the host, and how many of them the host keeps
for a gadget.

## Decision

**An `image` in the tree only names its picture. The bytes come from one of
two places:**

- **The gadget sends them under a key.** The bytes go to the host beside the
  tree. The SDK asks the view for the bytes of a key only while the host
  doesn't have them, so a picture is not sent again with every new tree.
- **They are a file of the gadget's package.** The tree names the path in
  the package, and the host reads the file itself.

A picture that the gadget has stored as a blob in its database has a way of
its own (ADR 192).

**The host holds a limited amount for each open view.** One picture has at
most 8 MiB, all pictures of a view together 32 MiB, and a tree at most 256
images. The SDK sends bytes only while they fit, and begins with the
pictures that are on screen. An image without bytes shows a placeholder.

**Files that a gadget has written itself are not a source.** A gadget can't
write files, as no interface of the gadget API does that. The source can
follow once there is one. The todo
`01M7XKCARH8ASZE1RDR7XY3CEV-show-images-from-a-gadgets-own-files-once-a-capability-writes-them.md`
has the plan for it.

## Consequences

- A view that shows more than 32 MiB of pictures at a time shows
  placeholders for the rest. They get their picture with a later update of
  the view, once other pictures have gone from the tree.
- An inline view comes with the answer to a search, and no picture bytes can
  be sent along with it. It can show only package files and stored blobs.
- The bytes are untrusted. The host decodes them apart from its other work
  (ADR 95).

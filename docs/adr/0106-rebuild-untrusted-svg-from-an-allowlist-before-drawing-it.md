# 106. Rebuild untrusted SVG from an allowlist before drawing it

Date: 2026-11-17

## Status

Accepted

## Context

A gadget can use an SVG file as its icon or show one as a picture, and a
website can have an SVG as its favicon. Torchsnap did not make these files,
so it has to expect one that is built to do harm.

An SVG describes a picture as a list of shapes. It can name other files to
draw, and it can repeat and nest shapes, so that a few lines cause a huge
amount of work. GPUI, the UI framework, draws SVG with the libraries `usvg`,
which reads the file, and `resvg`, which turns it into pixels. GPUI gives
its caller no way to change the options of `usvg`. With the default options,
`usvg` reads any local file that an `<image>` element names, so the SVG of a
gadget could make the launcher show a picture from the user's disk.

Searching a file for forbidden things before `usvg` reads it does not help
enough. Such a check has to understand every reference exactly as `usvg`
does. The first design did not, and it missed references that `usvg`
followed.

## Decision

Torchsnap rebuilds every SVG that a gadget or a website supplies out of a
short list of allowed elements and attributes, and draws the rebuilt one
with options of its own. `usvg` reads only the new text and nothing of the
original. So whatever is not on the list never reaches it, and the check and
`usvg` can't understand the file differently. The code is in
`crates/torchsnap-ui/src/svg_policy.rs`, and GPUI is not patched.

- **Allowed are plain shapes, groups and gradients.** What draws nothing,
  such as a title or an editor's own element, is left out. Any other element
  or attribute refuses the whole file.
- **A reference can only name a gradient of the same file.** Nothing on the
  list can load a file, and the options of `usvg` resolve no image either.
- **Everything that costs time or memory has a limit.** This covers, for
  example, the number of elements, the stops of a gradient and the layers
  that transparency needs. The picture is at most 512 pixels a side.
- **Numbers have a limit too.** A stroke takes ever longer to draw the
  farther it reaches. In a measurement with random curves, a reach of 2
  million pixels took 0.7 seconds and one of 20 million more than 300. So no
  coordinate, length or stroke width may be more than 500,000 pixels in the
  drawn picture. A transform that enlarges or moves its content lowers the
  limit for it.

Before the rebuild, Torchsnap refuses a compressed file and one that
declares XML entities, as both can grow without a limit when they are read.

**SVG that ships with the app is exempt.** The Heroicons, the icon set
compiled into the app (ADR 26), are drawn by GPUI. The emblem in Settings
uses a clip path, which is not on the list. It goes through
`decode_trusted_square`, which skips the checks. That function takes only
data that lives as long as the app, which is meant for files compiled in.
The compiler does not stop a caller that leaks other data to get there.

## Consequences

- An SVG with anything outside the list is not drawn, and the fallback icon
  or the placeholder of the picture shows instead. This is common: some
  editors write a `<style>` element, and masks, clip paths, text, dashed
  lines and filters are not allowed either. The docs site tells gadget
  authors [what an icon may
  use](https://docs.torchsnap.app/development/search/#icons).
- The limits bound the cost of a picture and don't remove it. A file within
  them can still take long, so these pictures are decoded on a pool of their
  own (ADR 95).
- `torchsnap-ui` depends on `resvg` itself, and on `simplecss`, with which
  it reads `style` attributes the way `usvg` does.

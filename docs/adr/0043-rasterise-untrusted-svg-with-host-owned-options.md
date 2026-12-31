# 43. Rasterise untrusted SVG with host-owned options

Date: 2026-11-17

## Status

Accepted

Amended by [48. Draw large collections, grids, details and images in launcher views](0048-draw-large-collections-grids-details-and-images-in-launcher-views.md): pictures decode on a shared pool of three threads, of which a gadget gets two.

## Context

`torchsnap_ui::image::decode_square` rasterised every SVG through GPUI's
`SvgRenderer`. At the pinned GPUI the renderer builds its `usvg::Options`
from `Default` plus fonts and takes no options from callers. usvg's default
image resolver reads any path an `<image href>` names, so a gadget's SVG
icon (an archive file or a data URL) or the SVG favicon of a website could
make the launcher draw a local image file. The same path had further costs
that a small document can trigger:

- usvg gunzips input that starts with `1f 8b` without a limit, and roxmltree
  expands internal entities without a limit at the top level of a document.
- usvg copies the target of every `<use>` into its own tree and parses a
  path's `d` again for each copy, converts a marker once per vertex of its
  path, and converts a mask, a clip path or a filter again for every element
  that references it with `objectBoundingBox` units.
- resvg allocates the tile of a `<pattern>` and the region of a filter at
  their own size times the scale without a clamp, and it draws every element
  with an `opacity` other than 1 into a layer of up to (5 x side)^2 x 4
  bytes.
- simplecss matches a descendant combinator by backtracking with no memo.
- tiny-skia compares every stop of a gradient for every covered pixel, and
  keeps the edges of a path in an insertion-sorted list whose cost grows with
  the square of their number.
- Text is laid out once per fallback font, and each missing glyph scans the
  installed fonts.
- usvg and any check written beside it read references differently: the
  spelling of an `href` or a `url()`, `inherit`, duplicate ids and chains of
  masks each made a first design of denylist checks miss something usvg
  followed.

## Decision

- Every SVG that goes through `decode_square` (gadget icons and SVG
  favicons of websites) is parsed by `torchsnap-ui` with its own `resvg`
  and options the app owns, after it has been rebuilt from an allowlist. GPUI is
  not patched. The Heroicons stay on GPUI's `svg()`: they are embedded in the
  binary and never come from a gadget.
- The rebuild (`svg_policy::sanitize`) reads the XML into a model of the
  elements it keeps, applies every check to the model, and writes a new SVG
  text from the model. usvg parses that text and nothing of the original.
  Whatever usvg would read beyond the lists below therefore never reaches it,
  and a check cannot read a document differently from what is written.
- Elements: `svg` (the root), `g`, `defs`, `path`, `rect`, `circle`,
  `ellipse`, `line`, `polyline`, `polygon`, `linearGradient`,
  `radialGradient` and `stop`. `title`, `desc`, `metadata` and every element
  outside the SVG namespace are left out with their content. Any other
  element refuses the document.
- Attributes: one global list of structure and geometry attributes
  (`viewBox`, `width`, `height`, `d`, `points`,
  `x`, `y`, `x1`, `y1`, `x2`, `y2`, `cx`, `cy`, `r`, `rx`, `ry`, `fx`, `fy`,
  `fr`, `transform`, `gradientTransform`, `gradientUnits`, `spreadMethod`,
  `offset`) and of presentation properties (`fill`, `fill-opacity`,
  `fill-rule`, `stroke`, `stroke-width`, `stroke-linecap`,
  `stroke-linejoin`, `stroke-miterlimit`, `stroke-opacity`, `opacity`,
  `display`, `visibility`, `color`, `stop-color`, `stop-opacity`,
  `shape-rendering`), written on whatever element carries them, plus `id` on
  gradients and `href` on gradients. An attribute in a namespace is left out
  (XLink's `href` reads as `href`). `class`, `role`, `focusable`, `aria-*`,
  `data-*`, `version`, `baseProfile`, `lang`, `overflow`, `clip-rule`,
  `enable-background`, `color-interpolation*`, `image-rendering`,
  `text-rendering`, `font-*`, `text-*`, `letter-spacing`, `word-spacing`,
  `dominant-baseline`, `preserveAspectRatio` and names starting with `-` are left out without a
  refusal. The dash and marker properties pass as `none` and refuse any
  other value. Every other attribute refuses the document.
- A `style` attribute is read with simplecss's declaration tokenizer, as
  usvg reads it, and becomes plain attributes of the rebuilt element: each
  declaration follows the rules of an attribute of the same name, replaces
  it, and a name outside the presentation list refuses the document. A list
  that simplecss cannot read to the end is converted as far as it parses.
  The rebuilt document has no `style` attribute, no `style` element and no
  class rules.
- References: `fill` and `stroke` hold either no `url(` at all or exactly
  `url(#id)` (surrounding spaces allowed) naming a gradient of the rebuilt
  document. A gradient's `href` is exactly `#id` naming a gradient, at most
  one `href` form per gradient. An `href` chain has at most 8 links and no
  loop. Gradient ids are unique. A `url(` in any other attribute refuses the
  document.
- Caps: 5000 elements, 1 MiB of attribute values, depth 64 (`svg` is level
  1), 64 stops per gradient (counted with those of its `href` chain), shapes
  times two times the largest stop count at most 65536, 256 elements with an
  `opacity` other than 1 (counted as written) and 8 on one chain of
  ancestors, and 16384 tokens in all `d` and `points` values (counted
  generously; a character outside digits, signs, dots, `e`, separators and
  the path commands refuses the document).
- The root: usvg takes the scale from the size of the root and its view box
  and falls back to other values (a `width` and `height` in percent, a
  `preserveAspectRatio` of `slice` that takes the larger scale, a view box it
  cannot read). The rebuilt root therefore states the box and nothing else
  about the scale: a `viewBox` of exactly four plain numbers (digits, signs,
  a point, an exponent; separated by spaces or commas), else a `width` and
  a `height` that are both plain numbers or `px` lengths, else the document
  is refused; so is a box whose smaller side is under 1e-6, because the
  scale is 512 over that side. The rebuilt root has that view box, the same width and height
  and no `preserveAspectRatio`, so usvg's scale is the one the number bound
  below assumes.
- Strokes: a `stroke-width` is inherited and applies in the space of the
  shape that uses it, which a transform may have scaled. The width is carried
  down the tree and checked at every shape against the bound of the shape's
  own space; `inherit` takes the inherited value. A `stroke-width` that is not a length counts as 1, as in usvg. A `stroke-miterlimit`
  above 10 is refused (a ratio: the spike of a miter join is up to the limit
  times the stroke width; usvg's default is 4).
- Numbers: the lengths and coordinates of the numeric attributes (`width`,
  `height`, `viewBox`, `x`, `y`, `x1`..`y2`, `cx`, `cy`, `r`, `rx`, `ry`,
  `fx`, `fy`, `fr`, `offset`, `stroke-width`) and every
  number of `d` and `points` are at most 500000 device pixels at the scale
  the picture is rendered with (512 pixels over the smaller side of the root's
  view, from its `viewBox`, else its `width` and `height`, else 100), and never
  more than 100000 user units. Units are converted first (`em` as 12, `ex` as
  6, `in` as 96, `cm` as 38, `mm` as 3.8, `pt` as 1.4, `pc` as 16, `%` of the
  larger side of the view); an unknown unit refuses the document. The numbers
  of one `d` or `points` value are also bounded together, because relative
  commands add up. A `transform` or `gradientTransform` may use `translate`,
  `scale`, `rotate` and `matrix` with their argument counts and no skew (a rotation about a point counts its centre twice), each
  number within the bound of the space above; the scale and the shift of
  nested transforms are tracked as upper bounds and the bound of the values
  below shrinks with them.
  The bound counts the numbers of a shape's own space; the shift of the
  space, half the stroke width and a rotation of the shape are not added to
  it, so a curve can reach about three times the 500000 pixels, near the
  2e6 pixels of the measured 0.7 s point below.
- Before the rebuild a document is refused when it starts with the gzip
  magic, is no UTF-8 text, contains `<!ENTITY` or has more than 100000 XML
  nodes. A plain `<!DOCTYPE>` still parses.
- The image resolvers of the usvg options return nothing, whatever an
  `<image>` names.
- An SVG from outside is rendered at most 512 pixels square.
  `decode_trusted_square` is the entry for the emblem: it takes
  `&'static [u8]`, which marks its input as data that lives for the whole
  run (`include_bytes!`) but does not enforce it, since `Box::leak` also
  type-checks. It parses the bytes with the same options and none of the
  checks above, and keeps the 8192 pixel clamp of GPUI's renderer. The emblem
  uses a clip path and could not pass the allowlist.
- Size and colours follow GPUI's renderer for an exact square: the scale
  from the document size and its division of premultiplied alpha.

## Consequences

- An SVG that uses anything outside the allowlist shows the default icon in
  the launcher rows, the sidebar and the Gadgets page. Common cases: a
  `<style>` element (Illustrator's default `class` rules), `use`, masks, clip
  paths, text, dash patterns and filters. Website favicons that use them
  fall back the same way.
- The checks bound the cost of what is allowed, they do not remove it. The
  figures are upper estimates from the sources, not measurements:
  - 5000 solid shapes covering a 512 pixel square are about 1.3e9 pixel
    writes.
  - 512 shapes with a 64-stop gradient are about 8.6e9 stop comparisons.
  - 256 opacity layers of up to 2560 x 2560 pixels are about 6.7 GB of
    writes one after another, and 8 nested ones are about 210 MB alive at
    once.
  - kurbo splits an arc into (1.1163 r / 0.1)^(1/6) cubics per turn, at
    least four, so with a radius at the bound of 1e5 an arc is about 11
    cubics. Circles, ellipses and rounded rectangles are four such arcs
    without a path token, so 5000 of them are about 220000 cubics. A path of
    16384 tokens is at most a few thousand segments, and tiny-skia keeps the
    edges of a path in an insertion-sorted list whose cost grows with the
    square of their number; no figure is known for that product.
  - The number bound comes from a probe of tiny-skia's stroker, 2700 random
    cubics stroked as wide as they are long, 512 pixels over a 24 unit view:
    a reach of 2e6 pixels took 0.7 s, 4.3e6 took 5.6 s, 8.6e6 took more than
    15 s and 2e7 more than 300 s. The bound of 500000 pixels keeps the reach
    well below the first of these.
  - Decoding runs on the image pool (ADR 39), three threads wide, of which
    one gadget's jobs take at most two, so for one gadget these figures
    multiply by two, and a decode that does not end holds one of the
    pool's threads.
- `torchsnap-ui` depends on `resvg` directly, without features of its own
  (GPUI's workspace dependency enables `text`, `system-fonts`,
  `memmap-fonts` and `raster-images` for the whole build), and on
  `simplecss`, which usvg uses for its style sheets.

# 110. Rasterise untrusted SVG with host-owned options

Date: 2026-11-17

## Status

Accepted

## Context

`torchsnap_ui::image::decode_square` rasterised every SVG through GPUI's
`SvgRenderer`. At the pinned GPUI the renderer builds its `usvg::Options`
from `Default` plus fonts and takes no options from callers. usvg's default
image resolver reads any path an `<image href>` names, so a gadget's SVG
icon (an archive file or a data URL) or the SVG favicon of a website could
make the launcher draw a local image file. The same path had further costs
that a small document can trigger:

- usvg gunzips input that starts with `1f 8b` without a limit.
- roxmltree expands internal entities without a limit at the top level of a
  document.
- resvg allocates the tile of a `<pattern>` and the region of a filter at
  their own size times the scale without a clamp.
- resvg decodes a GIF at the size of its first frame, where the `image`
  crate reports the logical screen.
- usvg copies the target of every `<use>` into its own tree and parses a
  path's `d` again for each copy, converts a marker once per vertex of its
  path, and converts a mask, a clip path or a filter again for every element
  that references it with `objectBoundingBox` units.
- simplecss matches a descendant combinator by backtracking with no memo, so
  a short selector over nested groups does not finish.
- Text is laid out once per fallback font, and each missing glyph scans the
  installed fonts.
- Every isolated group holds a layer while its children draw.

## Decision

- Every SVG that goes through `decode_square` (gadget icons, SVG favicons
  of websites and the embedded emblem) is rasterised by `torchsnap-ui` with
  resvg 0.46 and options the app owns. GPUI is not patched. The Heroicons
  stay on GPUI's `svg()`: they are embedded in the binary and never come
  from a gadget.
- The image resolver for strings returns nothing, so no path is ever
  opened. The resolver for data URLs accepts PNG, JPEG and WebP of at
  most 1024 pixels per side, read from the header with the format the mime
  type names. GIF, SVG and every other mime type are refused, which also
  means no nested SVG is parsed.
- The SVG is refused, and the fallback icon shows, when it
  - starts with the gzip magic or is no UTF-8 text,
  - contains `<!ENTITY` or has more than 100000 XML nodes,
  - has a `<style>` (in any namespace) with a combinator, an at-rule, a
    block inside a block or more than 256 selectors in all,
  - has a `<marker>`,
  - yields a tree with a pattern or a filter (CSS filter functions
    included),
  - expands to more than 250000 elements or 4 MiB of attribute value and
    text bytes once every `<use>`, `href` and `url(#id)` reference is
    followed (a reference cycle counts nothing where it closes, and a
    reference in a `<style>` is charged once per element),
  - expands to more than 64 text elements or 2048 characters of text, or
  - nests elements deeper than 64, counting what a reference brings in.

  A plain `<!DOCTYPE>` still parses. These checks run on the XML before usvg
  converts it (`svg_policy.rs`), except the pattern and filter checks, which
  look at the converted tree.
- An SVG from outside is rendered at most 512 pixels square.
  `decode_trusted_square` keeps the 8192 pixel clamp of GPUI's renderer for
  the emblem, which passes every other check.
- Text uses the installed system fonts. The font database loads when the
  first text is resolved. The default font selectors of usvg choose the
  face, so an unknown family draws in the system serif font.
- Size and colours follow GPUI's renderer for an exact square: the scale
  from the document size and its division of premultiplied alpha.

## Consequences

- Files that declare entities (some older Illustrator exports), compressed
  `.svgz` files, SVGs with pattern fills, filters, markers or styles with
  combinators, GIFs inside an SVG, nested SVG images and `<image>` or
  `<feImage>` references to paths do not draw.
- Not closed:
  - Decoder time and memory for rasters within the 1024 pixel cap.
  - The CPU time of what the checks allow: gradients, clip paths and masks
    within the budgets, text within its budget, fonts parsed by rustybuzz.
  - Untrusted pictures decode on the same blocking pool as gadget calls, so
    a hung decode holds a pool thread.
- `torchsnap-ui` depends on `resvg` directly, with the features GPUI
  enables (`text`, `system-fonts`, `memmap-fonts` and `raster-images`), and
  on `simplecss`, which usvg uses for its style sheets.

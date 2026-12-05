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
make the launcher draw a local image file. usvg also gunzips input that
starts with `1f 8b` without a limit, roxmltree expands internal entities
without a limit at the top level of a document, and resvg allocates the
tile of a `<pattern>` at the pattern's size times the scale without a
clamp. resvg decodes a GIF at the size of its first frame, where the
`image` crate reports the logical screen.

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
- The SVG text is refused when it starts with the gzip magic, is no UTF-8,
  contains `<!ENTITY`, has more than 100000 XML nodes, or yields a tree
  with a pattern. A plain `<!DOCTYPE>` still parses. Refused pictures show
  the fallback icon.
- Text uses the installed system fonts. The font database loads when the
  first text is resolved. The default font selectors of usvg choose the
  face, so an unknown family draws in the system serif font.
- Size and colours follow GPUI's renderer for an exact square: the 8192
  pixel clamp, the scale from the document size, and its division of
  premultiplied alpha.

## Consequences

- Files that declare entities (some older Illustrator exports), compressed
  `.svgz` files, SVGs with pattern fills, GIFs inside an SVG, nested SVG
  images and `<image>` or `<feImage>` references to paths do not draw.
- Not closed: the CPU time of filters and of many uses of one embedded
  raster up to usvg's element limit, and time and memory inside the
  decoders for rasters within the 1024 pixel cap.
- `torchsnap-ui` depends on `resvg` directly, with the features GPUI
  enables: `text`, `system-fonts`, `memmap-fonts` and `raster-images`.

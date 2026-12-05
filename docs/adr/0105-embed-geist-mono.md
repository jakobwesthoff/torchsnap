# 105. Embed Geist Mono

Date: 2026-11-17

## Status

Accepted

Amends [76. Embed Inter and the Heroicons and resolve shipped files by name](0076-embed-inter-and-the-heroicons-and-resolve-shipped-files-by-name.md)

## Context

Key caps, code in Markdown and the console's rows, header and key hints
were set in Menlo, a system font looked up by name. The pixel-exact
screenshot references contained that text, so they depended on the macOS
installation that drew them.

## Decision

- Geist Mono 1.9.0 is embedded with `include_bytes!` in `torchsnap-ui`,
  next to Inter: Regular, SemiBold, Italic and SemiBold Italic, the
  release's `GeistMono/ttf/` files unmodified (609 KB). `MONO_FONT_FAMILY`
  is `Geist Mono`, and `theme.fonts.mono` carries it.
- The font is under the SIL Open Font License 1.1 (Copyright 2024 The
  Geist Project Authors, no Reserved Font Name). The release's `OFL.txt`
  is `crates/torchsnap-ui/assets/fonts/GeistMono-OFL.txt`. The bundle ships
  it as `licenses/GeistMono-OFL.txt`, `THIRD-PARTY-NOTICES` names the files,
  and `ACKNOWLEDGEMENTS.txt` has a section for it between Inter and the
  Heroicons.
- Menlo is not named in source any more. The Inter and the Geist Mono
  faces are registered by two separate `add_fonts` calls, so a failing
  Geist Mono file leaves Inter registered.

## Consequences

- Every reference PNG with monospace text was regenerated with the
  embedded font.

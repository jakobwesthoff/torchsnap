# 150. Ship an emoji font with the Linux install

Date: 2026-12-10

## Status

Accepted

## Context

Emoji are drawn from a font that stores them in colour. There are several
formats for such a font, and GPUI, the UI framework, can draw only some of
them: small pictures (CBDT and sbix) and an older format of coloured shapes
(COLRv0).

The emoji font of a Linux system can be in the newer format COLRv1. On
Fedora it is, and GPUI draws nothing but blank space for its emoji. Nor does
it help to add a font that GPUI can draw under the same name. If there are
two fonts called "Noto Color Emoji", the one in COLRv1 wins.

## Decision

Torchsnap ships an emoji font of its own with every Linux install. It is the
version of Noto Color Emoji that stores pictures, which GPUI can draw. On
Linux every window names it as the font to fall back to when Inter lacks a
character.

We changed two things in the font:

- **Its name is "Torchsnap Emoji".** So a "Noto Color Emoji" on the system
  can't take its place. Its licence, the SIL Open Font License 1.1, can
  reserve the name of a font, but this font reserves none.
- **It has an entry for the letter "m"**, which shows an empty space. GPUI
  takes a font as a fallback only if it has an "m".

The font is a file in the resource directory (ADR 149) and is not embedded in
the binary like the other fonts (ADR 26). This keeps about 10 MB out of the
binary. Torchsnap registers it only for itself, when it starts, and installs
nothing on the user's system.

The macOS bundle does not contain the font, and no fallback is named there.

## Consequences

- An install without the font file still starts. It logs a warning and draws
  emoji as blank space.
- The screenshot tests on Linux take the font from the checkout, so a
  computer needs no emoji font of its own for them. They fail if the file is
  missing.
- A newer version of the font needs both changes again. The commands are in
  the module comment of `crates/torchsnap-ui/src/assets.rs`.

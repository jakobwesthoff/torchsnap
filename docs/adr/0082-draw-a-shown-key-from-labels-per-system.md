# 82. Draw a shown key from labels per system

Date: 2026-11-17

## Status

Accepted

## Context

Torchsnap shows keys in many places, for example as small key caps in the
footer of the launcher. A screen reader reads the same keys aloud.

Each system has its own way to write and to name them. The Control key is
the glyph ⌃ on a Mac and the word Ctrl on Linux. The key ↵ is called Return
on a Mac and Enter on Linux.

## Decision

Every key and every modifier key has a label for macOS and one for Linux. A
label holds two texts: what stands on the cap, and what a screen reader
says. The function `labels()` in `torchsnap_ui::keys` lists them all in one
place, once for the modifiers and once for the other keys.

- On a Mac, the caps show the glyphs of macOS. On Linux, the modifiers are
  words, such as Ctrl and Shift, and keys such as ↵ and ⌫ keep their glyphs.
- What is spoken comes from the labels and never from the caps, as a screen
  reader does not read the glyphs.
- The modifiers of a combination always stand in the order Control, Alt,
  Shift, Super. Alt is Option on a Mac, and Super is Command.

Which system counts follows from the keys that are bound (ADR 80), so a test
can show the keys of a Mac on Linux.

## Consequences

- A new key does not compile until both of its labels are given.
- Stored shortcuts, such as the one that opens the launcher, are shown and
  spoken with the labels of macOS on every system. The functions for them,
  such as `caps_of_accelerator`, do not know the system yet.

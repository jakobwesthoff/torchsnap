# 139. Show the launcher's scrollbars on hover only and follow the system in the other windows

Date: 2026-12-03

## Status

Accepted

## Context

macOS has two kinds of scrollbars. One shows only while it is needed and
lies over the content. The other is always there and takes a strip of its
own beside the content. By default, the system picks the kind by what is
connected: with an ordinary mouse, every app is told to show its bars all
the time.

For the launcher this is a poor fit. Its lists become narrower by 12 points,
and in the emoji grid that can cost a whole column. The launcher opens only
for a moment, and the user drives it with the keyboard. The settings, the
developer console and the update window are different: people read there and
use the mouse.

## Decision

In the launcher, a scrollbar shows only while the pointer is at the edge
where it stands, or drags it. It never takes a strip, whatever the system
says. This holds for the result list and for what gadgets show in the
launcher. The other windows do what the system says, like any other app.

Each scrollbar has a `ScrollbarVisibility`, which follows the system by
default. The launcher sets it to `OnHover` for its own list. For the content
of a gadget, the window decides and not the gadget: it answers once for all
lists, grids and scrolling areas in it.

There is one exception. A gadget can give an area the style
`overflow: scroll`, which asks for a bar that is always there, as in CSS. It
keeps this bar in every window. Whether gadgets should get more choice than
that is open
(`01M8XSVA1EHQ2PDZ4HD0T6N9CE-let-a-gadget-choose-how-the-scrollbar-of-its-scroll-views-shows.md`).

## Consequences

- The launcher looks the same with a mouse and with a trackpad, and its
  lists keep their full width.
- The same content of a gadget can show its scrollbar in the settings and
  hide it in the launcher.
- In the visual tests the system counts as one that always shows scrollbars.
  So the reference pictures of the other windows have bars, and those of the
  launcher have none.

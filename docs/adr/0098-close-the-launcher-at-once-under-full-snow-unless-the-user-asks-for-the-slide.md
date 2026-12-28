# 98. Close the launcher at once under full snow unless the user asks for the slide

Date: 2026-12-28

## Status

Accepted

Amends [82. Let a window show something before it fades out](0082-let-a-window-show-something-before-it-fades-out.md)

## Context

Full snow slides off before the launcher fades out, and a switch in Settings
turns that off (ADR 82). The switch was on by default. The slide is fun to
look at, but in daily use the wait after each command that closes a full
launcher is annoying.

## Decision

The switch is off by default. The launcher then closes without a wait, also
under full snow, and the snow starts anew at the next opening. The switch says
that the slide delays closing.

A value a user has already set stays as it is.

## Consequences

- Only a user who turns the switch on sees the slide.

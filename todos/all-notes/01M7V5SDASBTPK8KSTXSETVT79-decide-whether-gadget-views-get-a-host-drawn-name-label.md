---
title: "Decide whether gadget views get a host-drawn name label"
kind: investigation
component: ui
horizon: someday
origin: discussion
tags: [security, ux, gpui-rewrite]
---
# Decide whether gadget views get a host-drawn name label

From the gadget UI design round 2 (2026-11-20). The design had a "chip":
a small label in the launcher's search field with the gadget's icon and
name, drawn only by the host, while a gadget view is open, plus a marker
on it for gadgets not shipped with Torchsnap. Its purpose: once
third-party gadgets draw their own views, one could build a view that
looks like Torchsnap itself (for example "Torchsnap needs you to sign in
again, password:"); a label only the host can draw would always show
who is speaking. The maintainer decided against the chip and the marker
for now ("erstmal nicht") and asked for this todo to reconsider it some
day.

## Context

Without the chip the gadget UI design relies on these protections: the
search field, the frame and the footer are drawn only by the host;
gadget UI has no masked or secret input fields; gadgets use the host's
tones only, no own colours; no key caps in gadget content; a gadget's
messages show in the footer with the gadget's name in front. The design is in the trust section of the gadget UI architecture document attached to the todo "Finish the declarative gadget API and gadget UI rebuild", until it becomes an ADR.

## Options

- No label (current decision).
- A label on every gadget view, bundled ones included (one rule; changes
  the look of the calculator behind `=` and the emoji picker behind `:`).
- A label only on views of gadgets not listed in `gadgets/bundled.toml`.

## Revisit when

The todo "Make both gadget packages 1.0.0 with the additive-only
promise" is picked up, since third-party gadgets may then draw their own
views, or a spoofing problem with gadget views is reported.

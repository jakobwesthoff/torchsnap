---
title: "Colour the console gadget dots by hash with probing over the loaded gadgets"
kind: bug
component: ui
horizon: next
origin: request
tags: [gpui-rewrite, ux, logging]
---
# Colour the console gadget dots by hash with probing over the loaded gadgets

The developer console draws a colour dot per gadget in its source cell and source filter (rw-consolefix, 1c426ab9). Jakob decided how the colour is chosen (asqr 2026-11-16 18:22, replacing his 17:11 position rule): a stable hash of the gadget id picks each gadget's preferred colour among the 16; a gadget whose preferred colour is taken gets the next free one, with gadgets assigned in sorted order of the loaded gadgets. So a gadget keeps its colour across restarts and installs in almost all cases, no colour appears twice up to 16 gadgets, and a newly installed gadget moves at most the one it collides with. Plain hash was rejected because of collisions (about 50 % chance of a shared colour with 5 gadgets, 88 % with 8).

## Problem

Read in the code (2026-11-16, gpui-rewrite 7c9ba409): `ConsoleModel::dot_position` (`crates/torchsnap-app/src/windows/console/model.rs`) returns the gadget's place in the sorted set of gadget ids the console window has seen since it opened (the console has no port to the loaded gadget list). A gadget that logs for the first time later and sorts early therefore recolours every gadget after it while the window is open, and colours differ between sessions. The colours are `Colors::gadget_dot(position)` over `gadget_dots` (16 tokens, `crates/torchsnap-ui/src/theme/colors.rs`), which repeat after 16; the host source has a neutral dot.

## Suggested fix

1. Give the console the list of loaded gadget ids (from the app's gadgets model, which Settings already uses; through the console's port if the architecture test requires it), and recompute the assignment when that list changes.
2. Assignment: for each loaded gadget in sorted id order, start at a stable hash of the id modulo 16 (a fixed algorithm such as FNV-1a over the UTF-8 id, not `std` `DefaultHasher`, whose output may change between Rust releases), take the first free colour from there on (wrapping), and once all 16 are taken fall back to the preferred colour. A source that is not a loaded gadget (logged by a gadget that is gone) gets its preferred colour.
3. Tests: a gadget's colour equals its hash slot when nothing collides; two colliding ids get different colours, the later one in sorted order moved; adding a gadget changes at most the colour of the one it collides with; the colour is the same in a new console model with the same loaded set; 17 gadgets reuse a colour. Update the console references if a dot changes.

## Relations

- Part of: [Rework the GPUI developer console's layout and keys](01M7JC04HEW5G7ZAZSX0EDRFJH-rework-the-gpui-developer-consoles-layout-and-keys.md)

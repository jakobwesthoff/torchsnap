---
title: "Replace the image pool cooldown with two decode places per gadget"
kind: refactor
component: gadget-host
origin: request
tags: [gpui-rewrite]
---
# Replace the image pool cooldown with two decode places per gadget

U5 (branch `rw-u5core`, not merged) gives a gadget whose picture decode hung past 15 s a cooldown: no decodes for 60 s, doubling per further hang up to 30 min, with timers to resume, and (planned) a console record, a card note and a reset on restart. Jakob, 2026-11-21: too complex for a rare case ("Kanonen auf Spatzen"); use the simpler rule.

## Decision

Jakob, 2026-11-21: each gadget may have at most two decodes in flight on the shared image pool. A decode that hangs keeps one of the gadget's two places until it ends; the gadget goes on with the other. When both hang, only that gadget gets no pictures until one of them ends or the gadget starts again; other gadgets and website icons are unaffected. The bound on hung pool threads in total stays. When a decode of a gadget passes 15 s, its console gets one record and its card a host note (kind `Pictures`, from the shared host-note mechanism), cleared when the decode ends or the gadget starts again.

## What goes

The cooldown with its doubling, the timers that end it, and the resume logic.

## Context

Hangs need crafted data: the decoder is Rust, and pictures declaring more than 4096 pixels on a side are not decoded at all. Favicon lists decode two at a time, which is fast enough for small pictures.

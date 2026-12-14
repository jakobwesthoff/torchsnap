---
title: "XFCE test VM suspends after 14 idle minutes"
kind: bug
component: project
origin: implementation
tags: [linux, testing, tooling]
---
# XFCE test VM suspends after 14 idle minutes

The `xfce` test VM of `tools/linux-vm` suspends after 14 minutes without
input, and QMP `system_wakeup` does not bring it back: the guest needs a
`vm stop` and a new start. `docs/linux-port/vm.md` promises "no suspend"
for the guest session. Seen on 2026-12-12 in a clipboard test run in the
XFCE VM.

## Problem

`tools/linux-vm/kickstart/desktop-xfce.ks` writes the system default for
xfce4-power-manager with `inactivity-on-ac` = `14`, under a comment that
says "no suspend". xfce4-power-manager 4.20.0 reads the value as minutes
and treats only `0` as never (`src/xfpm-manager.c:436-445`, default
`DEFAULT_INACTIVITY_ON_AC 0` in `src/common/xfpm-config.h:34`), so it
arms a 14-minute sleep alarm.

## Impact

A long test in the XFCE VM (an idle watch, a wait for a timeout) ends in
a hung guest after 14 minutes, and the run has to start over.

## Suggested fix

Write `0` in the kickstart, with a test that reads the value from the
kickstart part, then rebuild the `xfce` image so its `clean` snapshot
carries the fix.

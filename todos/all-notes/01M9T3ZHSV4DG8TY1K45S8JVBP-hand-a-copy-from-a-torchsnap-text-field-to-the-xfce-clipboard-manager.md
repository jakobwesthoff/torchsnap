---
title: "Hand a copy from a Torchsnap text field to the XFCE clipboard manager at quit"
kind: bug
component: platform
origin: implementation
tags: [linux]
---
# Hand a copy from a Torchsnap text field to the XFCE clipboard manager at quit

On XFCE, quitting Torchsnap while text copied in one of its own text fields is the clipboard loses that text, and xfsettingsd's clipboard manager then refuses every later hand-off of every app until xfsettingsd restarts. Found on 2026-12-12 while building `crates/torchsnap-clipboard`. A fix inside the crate was built and tested, then taken out on 2026-12-14 to keep the crate small; this todo keeps it.

## Problem

A copy in a text field is owned by GPUI's own X11 window (`gpui_platform_linux` 0.3.0, `src/linux/x11/clipboard.rs`). At quit GPUI sends `SAVE_TARGETS` to the clipboard manager, but answers the manager's `MULTIPLE` request with property `None`, as it serves only exact targets. The clipboard manager of libxfce4ui 4.20.2 (`libxfce4ui/xfce-clipboard-manager.c`, around line 920) then clears its requestor but not the contents list it filled before, and refuses every later `SAVE_TARGETS`. libxfce4ui's upstream master had the same code on 2026-12-12.

Reproduced on 2026-12-12 in an XFCE 4.20 VM (Fedora 45) with a test owner that refuses `MULTIPLE`: one refused hand-off was enough, the state survived 300 s and another app taking the clipboard, and only a restart of xfsettingsd cleared it. GPUI sends the hand-off only while it still owns the clipboard, so only a quit with a Torchsnap copy as the current clipboard triggers it.

## Fix in Torchsnap, built and tested

`X11Clipboard::hand_off` in `crates/torchsnap-clipboard/src/linux/x11/mod.rs` took the clipboard over from GPUI before its hand-off, all within the one deadline `hand_off` gets:

1. Read the owners of `CLIPBOARD` and `CLIPBOARD_MANAGER` on a short, read-only connection. Without a manager there is nothing to do.
2. When the owner is not the crate's own window, ask X-Resource (`res_query_client_ids` with `LocalClientPID`) for the owner's process and compare it with `std::process::id()`. A match is GPUI's window.
3. Read the owner's content with the crate's capture code, claim it through the crate's owner thread without the own-write marker (it is the user's copy), and wait for the claim.
4. Hand off as usual. GPUI no longer owns `CLIPBOARD` and skips its own hand-off.

Tested on XFCE on 2026-12-13 (`take-over-check hello --hand-off 5` of the crate's example `clipboard_check`): the text survived the quit, and a later copy-and-quit in Mousepad still survived, so xfsettingsd kept working. Not tried on Xwayland, where X-Resource is not verified.

The code was removed from the crate on 2026-12-14. The attached `restore-gpui-takeover.diff` is the reverse of the removal, with the x11rb `res` feature, the example command and the tests. It applied cleanly on 2026-12-14 to the crate as it was then. The crate's `src/linux/x11/` has changed since and the patch no longer applies (`git apply --check`, 2026-12-26), so port it by hand along the steps above.

## Other fixes, tested the same day

Attached as well, each tested in the same VM:

- `libxfce4ui-4.20.2-clear-contents.patch`: four lines that clear the contents list after a refused `MULTIPLE`. This fixes the cause for every app and belongs upstream.
- `gpui_platform_linux-0.3.0-multi.patch`: GPUI serves `MULTIPLE`, about 50 lines. Belongs upstream in GPUI.
- `gpui_platform_linux-0.3.0-nosave.patch`: GPUI never sends the hand-off; the text is lost, but xfsettingsd keeps working.

## Done when

- On XFCE, a quit with a copy from a Torchsnap field as the clipboard keeps the text, and a later copy-and-quit in another app still survives.

## Decisions

- 2026-12-14, Jakob: the takeover leaves the crate for now; this todo documents the solution.

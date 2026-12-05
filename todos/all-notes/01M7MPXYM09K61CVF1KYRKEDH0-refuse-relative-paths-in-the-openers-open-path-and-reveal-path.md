---
title: "Refuse relative paths in the opener's open_path and reveal_path"
kind: improvement
component: platform
impact: low
origin: review
tags: [gpui-rewrite, rewrite-review, security, macos, capabilities]
---
# Refuse relative paths in the opener's open_path and reveal_path

Left over from the adversarial review of the GPUI rewrite, 2026-11-17 (finding O4-3, at `542da996`). The opener now runs `/usr/bin/open` with `--` before every gadget value and a null stdin, so a value starting with `-` can no longer reach open(1)'s option parser. What remains is a hardening the review called optional.

## Problem

`OpenerCap::open_path` and `reveal_path` (`crates/torchsnap-core/src/caps/opener.rs`, around lines 122-137) are boolean gates without a path check, and `crates/torchsnap-platform/src/macos/opener.rs` passes the path on as given. A relative path such as `notes.txt` is resolved by open(1) against the working directory of the Torchsnap process, which the gadget does not control and does not know. The Tauri build stat'ed the path first (`open_path` in tauri-plugin-opener).

## Suggested fix

Refuse a relative path in `open_path` and `reveal_path` with an error the gadget receives, in the cap or in the platform opener (decide where while implementing). Test: `open_path("notes.txt")` and `reveal_path("../x")` fail without starting a program, with a stub program that records a call.

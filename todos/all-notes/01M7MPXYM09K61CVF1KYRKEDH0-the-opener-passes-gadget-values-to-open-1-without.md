---
title: "The opener passes gadget values to open(1) without --"
kind: bug
component: platform
impact: high
origin: review
tags: [gpui-rewrite, rewrite-review, security, macos, capabilities]
---
# The opener passes gadget values to open(1) without --

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O4-3, at `542da996`). The rewrite's opener runs `Command::new("open")` looked up through PATH, with no `--` before the gadget-supplied URL or path, so a value starting with `-` is parsed as an option of open(1). The Tauri build ran `/usr/bin/open -- <path>` with stdio nulled.

## Problem

`crates/torchsnap-platform/src/macos/opener.rs` (around lines 17-52): `open_with("open", args)` with `[url]`, `[path]` and `["-R", path]`; stdin inherited. Tauri baseline: tauri-plugin-opener used the `open` crate 5.4.5 (`src/macos.rs` around 3-6: `Command::new("/usr/bin/open"); cmd.arg("--").arg(path)`), and `open_path` stat'ed the path first. `OpenerCap::check_scheme` returns Ok without parsing when the manifest grants schemes `["*"]` (`crates/torchsnap-core/src/caps/opener.rs`, around 141-143), and `open_path`/`reveal_path` are boolean gates without a path check (around 122-137). So `-aTerminal`, `-bcom.apple.Terminal`, `-f`, `-W` reach open(1) as options. Other platform code uses absolute tool paths (`/usr/bin/codesign`, `/usr/bin/osascript`, `/usr/bin/ditto`). Read in the code (2026-11-17).

## Impact

A gadget holding only `reveal-path` can call `reveal_path("-bcom.apple.Terminal")` and get `open -R -bcom.apple.Terminal`. Whether that launches the app is a hypothesis (needs a manual `open -R -bcom.apple.TextEdit` run); either way the gadget steers open(1)'s option parser, which the Tauri build did not allow. An app started from a shell with a user PATH runs whatever `open` comes first.

## Suggested fix

`Command::new("/usr/bin/open")`, `--` before every gadget value (`["--", url]`, `["--", path]`, `["-R", "--", path]`), stdin null. Optionally refuse a relative path in `open_path` and `reveal_path`. `open_with` takes the program so a test can substitute a stub.

## Test

A platform unit test over a stub program (a script that prints its arguments): `open_url("-aX")` passes `-- -aX`; `reveal_path(p)` passes `-R -- p`.

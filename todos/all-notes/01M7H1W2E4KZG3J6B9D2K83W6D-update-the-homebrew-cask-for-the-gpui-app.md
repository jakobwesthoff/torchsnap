---
title: "Update the Homebrew cask for the GPUI app"
kind: chore
component: project
origin: discussion
tags: [macos, gpui-rewrite]
---
# Update the Homebrew cask for the GPUI app

The Torchsnap cask lives in `jakobwesthoff/homebrew-tap` (`Casks/torchsnap.rb`), not in this repository. README step 9 of "Making a release" merges the tap's automatic version bump. The first GPUI release needs more than the bump: the cask was written for the Tauri app and carries paths and requirements that no longer fit.

## What to change

Read on 2026-11-16 in `Casks/torchsnap.rb` (version 0.16.0):

- `depends_on :macos` has no version. The GPUI app's floor is macOS 12.0 (ADR 65, which amends ADR 24, `packaging/macos/min-macos`), so the cask should say `depends_on macos: ">= :monterey"`, taken from that file.
- `zap trash` lists `~/Library/WebKit/app.torchsnap`, a WebKit data folder the GPUI app does not create, and the other paths (`~/Library/Application Support/app.torchsnap`, `~/Library/Caches/app.torchsnap`, `~/Library/LaunchAgents/Torchsnap.plist`, `~/Library/Preferences/app.torchsnap.plist`) have to be compared with what the GPUI app writes: the app directories of `torchsnap-core`, the log directory (`~/Library/Logs/Torchsnap/`, ADR 40) and the plist name of the login item in `crates/torchsnap-platform/src/macos/login_item.rs`.
- Keep `auto_updates true`, `depends_on arch: :arm64` and the `uninstall quit` line; they hold for the GPUI app.

## When

With the release candidate of the first GPUI release, once the bundle id, the login item and the log directory are final. The change is made in the tap repository, so this todo is closed from there.

## Decisions

- 2026-12-08, Jakob (asqr round 232): the lead compares the `zap` paths with what 0.17 writes and prepares the change; it goes to the tap on release day, on Jakob's word.
- 2026-12-08, Jakob (asqr round 233): change approved, against `Casks/torchsnap.rb` of tap commit `61f354c1` (version 0.16.0). The `zap` paths were compared with the code: app data `~/Library/Application Support/app.torchsnap` and cache `~/Library/Caches/app.torchsnap` (`crates/torchsnap-base/src/app_dirs.rs`), the LaunchAgent `~/Library/LaunchAgents/Torchsnap.plist` (`login_item.rs`), the logs `~/Library/Logs/Torchsnap`. Whether 0.17 writes `~/Library/Preferences/app.torchsnap.plist` was not checked on a Mac; the line stays, as `zap` of a missing path does nothing. Version and sha256 come from the tap's automatic bump.

```diff
-  depends_on :macos
+  depends_on macos: ">= :monterey"
@@ zap trash
     "~/Library/LaunchAgents/Torchsnap.plist",
+    "~/Library/Logs/Torchsnap",
     "~/Library/Preferences/app.torchsnap.plist",
+    # Left behind by Torchsnap 0.16 and older, which drew in a web view.
     "~/Library/WebKit/app.torchsnap",
```

---
title: "Write the login item on Linux"
kind: feature
component: platform
status: needs-discussion
origin: discussion
---
# Write the login item on Linux

`LoginItem` is missing on Linux and is not on the must-have list of the first release. It answers `PlatformError::Unsupported` today (`crates/torchsnap-platform/src/unsupported/login_item.rs`). Found in the survey of 2026-12-10.

## Goal

`LoginItem` through an XDG autostart entry or the Background portal. Then `Features::login_item` becomes true in Linux's `Platform`, which brings the Launch at login row back to the General page and the welcome; until then neither reads the login item.

## Open questions

- Autostart file or Background portal. The survey names both and picks neither.

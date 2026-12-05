---
title: "Let the user turn the log file off"
kind: feature
component: backend
origin: request
tags: [logging, gpui-rewrite]
---
# Let the user turn the log file off

Jakob, 2026-12-01 (asqr round 134, about the developer console and the log): "da muss nichts geschwärzt werden es ist ne entwicklerkonsole. wenn man das nicht haben will schaltet man sie ab und auch im log muss nichts geschwärzt werden wenn man es nicht will schaltet man es ab, wenn das noch gar nicht geht mach nen todo dafür, dass man das log abschalten kann". The developer console can be switched off already; the log file cannot.

## Today (read 2026-12-01)

- The log file's level is the setting `log_file.level` (`crates/torchsnap-settings/src/keys.rs`, `FileLevel { Trace, Debug, Info, Warn, Error }`, default Warn; an unknown stored value reads as Warn). There is no value that writes nothing.
- The Developer settings page offers the level with the description "Records at this level and above are written to the log file." (`crates/torchsnap-app/src/windows/settings/pages/developer.rs`, `LEVEL_DESCRIPTION`).
- ADR 0087 ("Write records at the chosen level to a log file in release builds") describes the file, its level and its text rule.

## To build

- An "off" choice for the log file: either a variant `FileLevel::Off` (stored as `"off"`) or a separate switch; the Developer page shows it, and the collector then writes no file (and does not create one).
- What an existing file does when the user turns logging off (left as is, or removed) is to decide when this is built.
- Tests for the stored value, the default staying Warn, and that no line reaches the file while off; ADR 0087 amended; the docs site's page about the log file.

# 139. Limit the host's warnings about a gadget's answers in the log file

Date: 2027-01-01

## Status

Accepted

Amends [40. Write records at the chosen level to a log file in release builds](0040-write-records-at-the-chosen-level-to-a-log-file-in-release-builds.md)

## Context

A gadget answers the host's calls with effects, a catalog, view trees and
search rows. When the host refuses a part of an answer, it writes a warning
about the gadget. The gadget can cause such a warning with every call. The log
file limited only what the gadget writes itself and the host's records of its
capability calls, so a broken gadget could fill the file with these warnings
and rotate the host's own records out of it.

## Decision

The second class of the per-gadget limit takes every host record a gadget can
cause as often as it likes: the records of its capability calls, and the
warnings and lower records under the targets `gadget.effect`,
`gadget.catalog`, `gadget.lane`, `gadget.ui` and `gadget.search`.

Errors under these targets are failed calls, such as a trap, and stay
unlimited.

## Consequences

A flood of refused answers costs a gadget its own share of the file and no
more. The limited warnings are cut to 1 KiB like the other limited records.

A gadget that answers a call with an error still writes one Error record per
call without a limit.

A new host warning about a gadget's answer goes under one of the named
targets, or its target is added to the list in
`crates/torchsnap-base/src/console/file_limit.rs`.

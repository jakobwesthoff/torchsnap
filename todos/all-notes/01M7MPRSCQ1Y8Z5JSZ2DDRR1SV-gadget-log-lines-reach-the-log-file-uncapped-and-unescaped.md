---
title: "Gadget log lines reach the log file uncapped and unescaped"
kind: bug
component: backend
origin: review
tags: [gpui-rewrite, rewrite-review, logging, security]
---
# Gadget log lines reach the log file uncapped and unescaped

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (findings O3-5 and O4-7, at `542da996`). A gadget's warn or error message goes into `~/Library/Logs/Torchsnap/torchsnap.log` raw: no length cut, no escaping of newlines. A gadget can forge host-looking log lines, write a line of any size, and rotate the host's own records out of the file.

## Problem

`crates/torchsnap-core/src/console/collector.rs`, `record_guest` (around lines 376-394), hands the message to the file mirror before `Record::new`/`push`, which is where `cut_middle(.., MAX_MESSAGE_BYTES)` (4 KiB, `record.rs` around 15 and 238) applies. `crates/torchsnap-app/src/log.rs` `write_guest` (around 131-138) formats `"{time} {LEVEL} gadget:{id}: {message}"` verbatim. `LogFile` writes a line of any length into an empty file (`file_log.rs`, around 83-90), and the queue holds 256 such lines (around line 33). In release the mirror is on with the console off (ADR 0091), so no setting is needed. Read in the code (2026-11-17).

## Impact

The file is what users attach to bug reports. A gadget can log `x\n2026-11-17T10:00:00+01:00 ERROR torchsnap_core::updates: …` to plant a host-looking line, or warn in a loop with large messages (a dumped HTTP body) to rotate the 2 x 1 MiB file and push out real update or crash errors. A single 500 MB warn line costs 500 MB in the queue and on disk.

## Suggested fix

Cut the message to `MAX_MESSAGE_BYTES` with the same `cut_middle` before the file and stderr mirrors, and escape control characters (`\n`, `\r`, other C0, DEL) so one guest record is one line. Optionally rate-limit guest file lines per gadget (for example N per minute, then one "suppressed" line). The host mirror of the related todo uses the same cap.

## Test

Collector or app test: a guest warn "a\nb" leaves exactly one escaped line; a 10 MiB (or 1 MiB) message gives a line of at most 4 KiB plus prefix and ellipsis.

## Relations

- Relates to: [Host console records never reach the release log file while the console is off](01M7MPRS9S4YW18D1ASW4NSZ4F-host-console-records-never-reach-the-release-log-file-while-the-console.md), the host mirror needs the same cap

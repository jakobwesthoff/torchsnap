# 93. Report no target monitor in the control status

Date: 2026-12-27

## Status

Accepted

Amends [32. Drive the GPUI app over the control channel in an isolated test instance](0032-drive-the-gpui-app-over-the-control-channel-in-an-isolated-test-instance.md)

## Context

ADR 32 has the launcher methods keep their reply shapes. The reply of
`status` carried `target_monitor`, the monitor the launcher was last
placed on. Every place that built the reply set it to `null`.

## Decision

The reply of `status` has no `target_monitor`.

## Consequences

A script that reads the key, such as with `jq '.result.target_monitor'`,
still reads `null`. A script that checks whether the key is there no
longer finds it.

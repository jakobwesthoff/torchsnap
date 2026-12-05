---
title: "Build or delete the unused canonical_patterns diagnostics in the filesystem allowlist"
kind: refactor
component: gadget-host
impact: low
tags: [capabilities]
---
# Build or delete the unused canonical_patterns diagnostics in the filesystem allowlist

`FsAllowlist` keeps a `canonical_patterns` field that its doc comment says is for diagnostics. Those diagnostics were never built, so the field costs memory per gadget and the comment promises behavior that does not exist.

## Problem
`FsAllowlist` carries a `canonical_patterns: Vec<String>` field
whose doc comment says it is "retained only for diagnostics
(e.g. logging which patterns a denied request was checked
against)" (`FsAllowlist` in `crates/torchsnap-core/src/caps/filesystem.rs`).
The field is `#[allow(dead_code)]` and nothing in the codebase reads it
except one test asserting it is non-empty. Still so on R3's branch
`rw-r3async` (2026-11-20).

The diagnostics the comment describes were never built: a denied
request produces `FilesystemError::PermissionDenied` with the fixed
text "the path is outside the paths the gadget may use"
(`resolve_request`) and no mention of the patterns consulted, and no
log entry is emitted anywhere in the deny path. Since `4dce650c` the
message names no path on purpose, because a requested path can come from
what a person typed and the text reaches the log file.

## Impact
When a gadget author's read is denied, the only signal is
that fixed text. They cannot see what the
compiled allowlist actually contains, which matters because
compilation canonicalizes prefixes (for example `/var` becoming
`/private/var`) and substitutes variables. Debugging manifest
patterns requires reading host source. Meanwhile the field
costs memory per gadget and the comment promises behavior that
doesn't exist.

## Suggested fix
Either build the promised diagnostics or delete the field and the
claim. Building them means a debug record of the compiled
`canonical_patterns` when returning `PermissionDenied` (once per gadget,
or with the console on), not text in the error the gadget gets back,
and without the requested path, for the privacy reason above. That is
genuinely useful for gadget development and the data is already there.
Either way the `#[allow(dead_code)]` goes, which the project's rule
against silencing lints asks for anyway.

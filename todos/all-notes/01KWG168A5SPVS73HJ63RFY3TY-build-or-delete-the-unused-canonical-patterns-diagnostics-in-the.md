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
against)" (`FsAllowlist` in `crates/torchsnap-gadget-services/src/caps/filesystem.rs`).
The field is `#[allow(dead_code)]`. Its only readers are test code: the
test-support-only helper `FilesystemCap::below_root` (`#[cfg(any(test,
feature = "test-support"))]`, which checks every pattern lies below the
test root) and one test asserting it is non-empty. No production code
reads it. Checked in the code on 2026-12-05. Deleting the field means moving the
check of `below_root` to another form of the patterns.

The diagnostics the comment describes were never built: a denied
request produces `FilesystemCapError::Denied` with the fixed
text "the path is outside the paths the gadget may use"
(`resolve_request`) and no mention of the patterns consulted. The host
records a denied read, metadata or open call as a warning with the same
text (`crates/torchsnap-gadget-runtime/src/runtime/host/fs.rs`), which
does not list the patterns either. The message names no path on purpose, because a requested path can come from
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

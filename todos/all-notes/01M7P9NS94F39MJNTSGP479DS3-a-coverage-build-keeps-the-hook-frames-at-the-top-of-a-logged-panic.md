---
title: "A coverage build keeps the hook frames at the top of a logged panic stack"
kind: bug
component: backend
impact: low
origin: implementation
tags: [gpui-rewrite, logging, testing]
---
# A coverage build keeps the hook frames at the top of a logged panic stack

Found by the lead's coverage run of 2026-11-18 at 3f87d8e8 (`just coverage`): the test `a_recovered_panic_leaves_exactly_one_log_line_with_its_stack` in `crates/torchsnap-app/tests/crash_hook.rs:304` fails, so `just coverage` exits 101 and the remaining test binaries do not run.

## Problem

`file_stack` in `crates/torchsnap-app/src/log.rs` skips the leading run of machinery frames by symbol path and by source path. The source-path markers (log.rs around line 134) are `torchsnap-core/src/console/stack.rs`, `torchsnap-app/src/crash.rs` and `torchsnap-app/src/log.rs`. In a cargo-llvm-cov build the hook's frame prints as `{closure#0} (./src/crash.rs:251:41)`, a path relative to the crate, so no marker matches and the hook, `Box<dyn Fn>::call`, `std::panicking::*` and `panic_fmt` stay at the top of the stack.

Debug builds print the full path and release builds print `/torchsnap/crates/...` after `--remap-path-prefix` (`just/bundle.just:65`), so both still match; only builds that print crate-relative paths are affected. Seen in the coverage log, not checked in other build modes.

## Impact

`just coverage` fails and its numbers stop at the crash_hook test binary. In a build with crate-relative paths, a logged panic stack starts inside the hook.

## Suggested fix

Recognise the hook's own frames independent of the path form, for example by the frame's address range or a marker frame the hook calls through, rather than adding `./src/crash.rs` (which another crate could also have). Test under the path form the coverage build prints.

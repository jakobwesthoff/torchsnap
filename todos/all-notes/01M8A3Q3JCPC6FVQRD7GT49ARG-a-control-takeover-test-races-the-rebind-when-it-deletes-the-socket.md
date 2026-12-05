---
title: "A control takeover test races the rebind when it deletes the socket directory"
kind: bug
component: backend
impact: low
origin: implementation
tags: [testing, concurrency, gpui-rewrite]
---
# A control takeover test races the rebind when it deletes the socket directory

`takeover_tests::a_missing_socket_prepares_the_directory_before_it_is_bound_again` in `crates/torchsnap-control/src/takeover_tests.rs` failed once on 2026-11-25 (gpui-rewrite 655cf2b5c plus a settings-store change that does not touch the control crate) and passed on the rerun (98 of 98). The failure:

```
panicked at crates/torchsnap-control/src/takeover_tests.rs:196:37:
the directory goes with the file: Os { code: 66, kind: DirectoryNotEmpty, message: "Directory not empty" }
```

## Problem

The test starts the control server with a 20 ms watch interval, then deletes the socket's directory with `std::fs::remove_dir_all(&short)` to simulate the socket going missing. Read in the code, not reproduced: `remove_dir_all` lists the directory and removes its entries, and when the server's watch tick binds a new socket (or prepares the directory) in between, the final `rmdir` finds the directory not empty. The test steers a production path with a real timer and has no gate between the deletion and the next tick.

## Suggested fix

Make the deletion and the server's next tick ordered: hold the watch tick (a gate in the test's mock host, or a longer interval with an explicit tick the test triggers) until the directory is gone, then let it run. Run the test ten times by name (`just test-repeat 10 torchsnap-control takeover_tests::a_missing_socket_prepares_the_directory_before_it_is_bound_again`) before and after.

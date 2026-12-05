# Why a build writes so much (2026-11-25)

Measured on macOS with the kache build cache, the machine otherwise idle,
writes read from the disk's write counter around each command. "Touch"
means one source file's mtime changed, as after a one-line edit.

## Measurements

| What | Seconds | GB written |
|---|---|---|
| touch torchsnap-ui, `cargo test --workspace --no-run`, kache as configured | 58 | 3.04 |
| the same with `KACHE_CACHE_EXECUTABLES=false` | 33 | 0.62 |
| touch torchsnap-app, `cargo test --workspace --no-run` (executables not cached) | 43 | 0.49 |
| touch torchsnap-app, `cargo test -p torchsnap-app --test crash_hook --no-run` | 2 | 0.11 |
| touch torchsnap-app, `cargo test --workspace --test crash_hook --no-run` | 2 | 0.11 |
| touch torchsnap-base (lowest crate), `cargo test --workspace --no-run` (executables not cached) | 44 | 1.34 |
| fresh working copy, first `cargo test --workspace --no-run` (executables not cached, kache hits otherwise) | 80 | 4.04 |
| running all tests of both workspaces, nothing built | 74 | 1.63 |
| full gate (each step of `just fullcycle` once, warm working copy) | 707 to 884 | 9.5 to 12.6 |

Where the 3.04 GB of the first line went (files newer than the build
start): 1,173 MB dSYM bundles, 1,081 MB new files in kache's store, 327 MB
test executables (17), 263 MB object files, 232 MB the rest.

kache's daemon wrote 7 MB during a workspace test build. One working
copy's target directory was 31 GB: 2,046 rlibs (10.7 GB), 3,681 object
files (3.7 GB), 344 executables (5.1 GB) and 94 dSYM bundles.

## Findings

1. **kache cached every linked test binary and made a dSYM for it**
   (`cache.cache_executables`, default true on macOS). A test binary of a
   crate that just changed is never hit again, so both are pure writes:
   about 80 % of an incremental test build. Turning it off cut 3.04 to
   0.62 GB and 58 to 33 s.
2. **One test depended on that dSYM.**
   `crash_hook::a_recovered_panic_leaves_exactly_one_log_line_with_its_stack`
   checks that the first frame of the logged stack names
   `tests/crash_hook.rs`. Without a dSYM that frame (an inlined closure of
   the test crate) had no file and line, while every other frame resolved
   through the object files (`split-debuginfo = "unpacked"`). It passed only
   because kache ran dsymutil.
3. **Building more test binaries than the run needs.** `--workspace`
   relinks every test binary downstream of the change: 0.49 GB for an app
   change against 0.11 GB for the one binary. `cargo test --workspace
   --test <name>` builds one binary with the workspace's feature resolution.
   `-p` in a working copy that has not built that feature set yet rebuilds
   the dependency graph: 916 crates, 11.2 GB on the first pass.
4. **The number of full gate runs.** Each gate run writes 9.5 to 12.6 GB,
   about half of it the workspace test build; the gate builds the workspace
   in several flavours (clippy debug, clippy with the visual-tests
   features, clippy release, rustdoc, the test profile, the dev profile of
   the debug bundle).
5. **Fresh working copies.** The first build in a new one writes about
   4 GB even with kache hits.
6. **Running the tests** writes 1.63 GB per full pass (temp directories,
   SQLite with fsync); four crates are 78 % of it (todo
   01M89VN4HEHQ6JDWAFFAKJGECC).

Judged second order: merging torchsnap-app's 13 integration test binaries
(about 1 GB per full relink, but the binaries are 13 processes with global
state, so a merge needs isolation work), `debug = false` for dependencies
(dependencies are not rebuilt on an edit, so it only shrinks cold builds),
capping kache's store (does not reduce the writes).

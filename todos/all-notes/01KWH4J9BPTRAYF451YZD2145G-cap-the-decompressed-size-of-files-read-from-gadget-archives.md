---
title: "Cap the decompressed size of files read from gadget archives"
kind: bug
component: gadget-host
tags: [security, gpui-rewrite, rewrite-review]
---
# Cap the decompressed size of files read from gadget archives

Reading a file from an installed gadget archive has no limit on its decompressed output, and the read pre-allocates from a size the archive declares itself. A zip bomb under the 16 MiB install limit expands without bound on the startup load path. A crafted installed gadget can therefore stop the host from starting, and it keeps doing so on every launch until the archive is removed by hand.

## Problem
`ArchiveSource::read_file` (`source.rs:446-466`) pre-allocates from
the zip entry's self-reported uncompressed size and then reads the
whole entry with no output bound:

```rust
let mut buf = Vec::with_capacity(entry.size() as usize); // attacker-controlled size
entry.read_to_end(&mut buf)...;
```

`entry.size()` is attacker-controlled: `ZipFile::size()` returns the
central-directory / local-header `uncompressed_size` (including the
ZIP64 64-bit override), and the `zip` crate validates it against
nothing at parse time. Two independent failure modes, both confirmed
against `zip` 8.5.0:

**Mode 1, oversized `with_capacity`** (needs a lying, inflated
header). `Vec::with_capacity(entry.size() as usize)` allocates up
front, before any body byte is read. The `u64 as usize` cast is an
identity on the 64-bit target (no saving truncation). For a huge
declared size, `> isize::MAX` panics via `capacity_overflow()`
(and release does not set `panic = "abort"`, so it unwinds). A size
that is merely huge but `<= isize::MAX` (e.g. 100 GB) asks the allocator,
which aborts unconditionally via `handle_alloc_error` on refusal. Under
memory overcommit it reserves virtually and then faults pages in on the
`read_to_end` until the OOM killer fires.

**Mode 2, zip bomb** (needs an honest small `compressed_size`, large
actual output). This is the more important mode, and it defeats the
declared size entirely. The crate bounds only the *input* stream
(`take(compressed_size)`); nothing bounds the *output*. For
`Deflated`, the decoder ignores the declared `uncompressed_size`
(that argument is `#[allow(unused)]` for deflate; only LZMA and legacy
codecs use it), and `read_to_end` grows the `Vec` until the deflate
stream ends. A few-KB entry can decode to gigabytes. The CRC32 check
does not help: a *truthful* bomb (real 4 GB of zeros, honest CRC,
honest `uncompressed_size`) passes it. So `read_to_end` will happily
exceed even a truthful-looking `size()`. The declared size is never
used as an output bound.

The `zip` crate offers no decompressed-size limit in 8.5.0 (no
`read::Config` option; its own `ZipFile::extract` has the identical
`Vec::with_capacity(file.size() as usize)` bug). The cap must live in
Torchsnap.

**All uncapped read sites, and when they fire:**
- `read_file` (`source.rs:446-466`), reached by WASM asset serving
  (`protocol.rs:147`), sidebar-icon reads (`bridge.rs:193`), the
  `assets::read` host import (`bridge.rs:861`), and **SQL-migration
  reads at gadget load** (`bridge.rs:192-193`, from
  `load_single_wasm_gadget`, `lib.rs:1188`).
- `read_wasm` → `read_file` (`cached_component.rs:244-247`), fired
  lazily on first activation or instantiation.
- `ArchiveSource::open`'s `manifest.toml` `read_to_string`
  (`source.rs:423-426`). This read is **also uncapped**, and it runs
  unconditionally at both install (on the staged copy,
  `gadget_install/staging.rs:74`) and startup load
  (`open_gadget_source`, `lib.rs:1139-1145`).

Install now rejects archives whose file is larger than 16 MiB
(`gadget_install/staging.rs:26`). That caps the compressed size only.
A zip bomb under 16 MiB still expands without limit on these reads.

## Impact
Denial of service only. There is no memory disclosure and no code
execution. The attack needs the user to install a malicious `.torchsnap`,
which is the plugin system's expected threat surface. That keeps it out
of high.

It is above low because the trigger is reliable and zero-effort, and it
hits at the worst time. The `open()` manifest read and the migration
reads fire during **startup gadget load**, not on some obscure later
asset request. A crafted installed gadget can therefore crash the
host **on launch**. Installed user gadgets are auto-loaded every start,
so the crash **persists across restarts** until the archive is removed
manually from `<app_data_dir>/gadgets/`. The app cannot be used to
uninstall it because it dies before the UI comes up. That boot-loop
property is why this rates **medium** rather than low. The fact that it
also fires on `read_wasm` at activation raises the practical rating
within DoS: from "OOM when you open one of its screens" to "prevents the
host from starting at all."

## Suggested fix
The runtime output cap is the mandatory, sufficient control.
Everything else is defense-in-depth or fail-fast ergonomics.

**(a) Bound the decompressed read (fixes mode 2, the real defense).**
Replace the unbounded read with a `take`-limited read plus a
sentinel:

```rust
let mut buf = Vec::with_capacity(std::cmp::min(entry.size(), CAP) as usize);
entry.take(CAP + 1).read_to_end(&mut buf)   // io::Take caps peak memory at CAP+1
    .with_context(|| format!("decompressing gadget file `{path}`"))?;
anyhow::ensure!(
    buf.len() as u64 <= CAP,
    "gadget file `{path}` exceeds the {CAP}-byte decompressed size limit"
);
```

`ZipFile: Read` and we own `entry`, so `.take(n)` (by value into
`io::Take<ZipFile>`) is fine. `CAP + 1` lets exactly-`CAP` pass while
making `> CAP` detectable. Peak memory is bounded to `CAP+1`
regardless of the declared size or deflate ratio.

**(b) Fix the pre-allocation (fixes mode 1).** The
`min(entry.size(), CAP)` clamp above already caps the initial
allocation at `CAP`, so a lying inflated header can no longer trigger
the huge alloc. `try_reserve` is optional, and with the clamp it is
more than the job needs: the pre-alloc is at most tens of MB, and if
that fails the host is already out of memory. A tiny fixed initial
capacity plus growth would remove all trust in `size()` at the cost of
some reallocs. The clamp is preferable because it keeps the single-allocation
fast path for honest files. Either is correct.

**(c) `manifest.toml` read: same treatment, tighter cap:**

```rust
entry.take(MAX_MANIFEST_BYTES + 1).read_to_string(&mut toml_source)...;
anyhow::ensure!(toml_source.len() as u64 <= MAX_MANIFEST_BYTES, "...");
```

`read_to_string` already rejects non-UTF-8, so no behaviour change
for legit manifests.

**(d) Do not rely on header or ratio validation at `open()` as the
primary control.** Validating `entry.size()` against a cap catches
mode 1 only. A zip bomb declares an honest size and defeats it. A
compression-ratio heuristic is likewise unreliable, because the declared
size can be honest-huge or lying-small. Header validation is an
acceptable cheap early-out for mode 1, but it must not replace the
runtime `take` cap. Recommendation: skip the ratio heuristics and keep
the hard runtime cap.

**(e) Install-time fail-fast (optional hardening).**
Staging already copies the archive and opens the copy
(`gadget_install/staging.rs:64-74`). Adding a capped `read_wasm()`
there rejects an oversized or bomb WASM at install with a clear error
rather than at first activation. Low cost, optional given the runtime cap.

**(f) Where the caps live, and a distinct WASM cap.** `read_wasm` is a
trait default delegating to `read_file`, but WASM binaries warrant a
larger cap than generic assets. Add a private
`ArchiveSource::read_entry_capped(path, cap)`, have `read_file` call
it with the asset cap, and **override `read_wasm` on `ArchiveSource`**
to call it with the WASM cap. Define the caps as named module consts.

**Concrete cap values** (grounded in measured artifacts: real gadget
WASM ranges 152 KB to 1.6 MB, bundled archives 172 to 540 KB):

| Read | Const | Cap | Rationale |
|------|-------|-----|-----------|
| WASM binary (`read_wasm`) | `MAX_WASM_BYTES` | 64 MiB | ~40× the largest current gadget; room for future multi-MB components while bounding a single alloc. |
| Generic assets (`read_file`: bundles, images, migrations, data) | `MAX_ASSET_BYTES` | 32 MiB | Biggest legit assets sit under 1 MB today; generous headroom. |
| `manifest.toml` | `MAX_MANIFEST_BYTES` | 1 MiB | Manifests are hundreds of bytes to low KB. |

SQL migrations flow through `read_file`, so 32 MiB covers them. A
dedicated tighter migration cap (e.g. 4 MiB) is reasonable but not
necessary. The chosen values are 20 to 40 times above current maxima, so no
realistic gadget breaks. Raise the asset const if future gadgets
bundle large media. The `take` cap adds no measurable cost to honest
reads, because the decoder stops naturally well before `CAP+1`.

## Caveats
- Header validation alone is insufficient (mode 1 only). Ship the
  runtime `take` cap regardless, since it closes the zip-bomb vector.
- The `zip` crate offers no decompression limit in 8.5.0 (its own
  `extract` has the identical bug). Do not wait for an upstream fix.
- CRC does not protect you. A truthful bomb passes it.
- `DirectorySource` is a secondary vector. Its reads use
  `std::fs::read`, pre-allocating from real file metadata rather than
  an attacker's lie, and its sources are `Dev` (repo-local,
  debug-only) or `Builtin`, which are trusted. Capping it for symmetry is
  defensible but lower priority than `ArchiveSource`, where untrusted
  input enters.
- 32-bit hosts would truncate `entry.size() as usize` and
  accidentally soften mode 1, but that is not the shipping target.
  The fix makes it moot. `file_exists` is unaffected (no body read).

## Tests to accompany the fix
- Zip-bomb read: a Deflated entry decompressing past the cap (zeros
  compress about 1000:1, so a small fixture works). Assert `read_file` and
  `read_wasm` return `Err`, not OOM. Make the cap overridable in
  `cfg(test)` (or expose the const) so the fixture stays small.
- Oversized manifest: `manifest.toml` exceeding `MAX_MANIFEST_BYTES`.
  Assert `open()` returns `Err`.
- Within-cap regression: a legit 1 to 2 MB WASM and normal assets still
  read byte-for-byte (existing archive tests keep passing).
- Note: forging a lying inflated `uncompressed_size` (pure mode 1) is
  awkward with `ZipWriter`, which writes truthful sizes. Cover the
  clamp indirectly by asserting peak allocation stays bounded, or by
  hand-patching the central directory for an explicit mode-1 case.

## Key files
`source.rs:406-466` (both bugs), `cached_component.rs:244-247`
(`read_wasm` at activation), `bridge.rs:188-199` (migration reads at
load), `lib.rs:1139-1147,1188` (startup load path),
`gadget_install/staging.rs:64-74` (install path), `protocol.rs:147` (asset
serving).

## Update (2026-11-06)

Torchsnap is on `zip` 9.4.1. `read_file` in `crates/torchsnap-core/src/wasm/source.rs` is still uncapped. No decompression limit option was found in `zip-9.4.1/src/read/config.rs`; check that again when working on this.

## GPUI app: two new read sites, and a panic aborts there (review 2026-11-17)

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O4-6, at `542da996`). The read sites and the "unwinds" reasoning above describe the Tauri build. In the GPUI app `ArchiveSource::read_file` is also reached from two new places, both in GPUI background tasks: `crates/torchsnap-app/src/adapters/launcher.rs` `gadget_asset_bytes` (around lines 166-180, called from `icon_bytes_of`, run in `cx.background_spawn` at `windows/launcher/mod.rs` around 853-859) and `adapters/gadgets.rs` `icon_bytes` (around 121-139, the manifest icon on the Gadgets page). GPUI's mac dispatcher runs those tasks through `extern "C" fn trampoline` (Zed `faf8f0b6`, `crates/gpui_apple/src/dispatcher.rs` around 192-200) with no catch, so a panic there aborts the process. `source.rs` still does `Vec::with_capacity(entry.size() as usize)` without `take()` (around line 446); `checked_icon`'s size cap (`gadget_icon.rs`, around 106) runs only after the whole entry is read.

Consequence: a crafted user gadget whose icon entry declares a huge size (a lying zip64 size or an allocation failure) kills the app whenever the Gadgets page or one of its launcher rows shows. Fix in addition to the general cap: icon reads use a per-call cap, for example `read_file_capped(path, gadget_icon::MAX_FILE_BYTES)`. Extra test: `icon_bytes_of` on an `ArchiveSource` whose icon entry declares size 2^62 returns None without panicking.

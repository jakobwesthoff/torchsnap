---
title: "Fail an oversized gadget WASM component at install and cap directory source reads"
kind: improvement
component: gadget-host
impact: low
origin: review
tags: [security, gpui-rewrite, rewrite-review]
---
# Fail an oversized gadget WASM component at install and cap directory source reads

Left over from the work on decompressed sizes in gadget archives (adversarial review of the GPUI rewrite, 2026-11-17, finding O4-6). Reads out of an `ArchiveSource` are capped now: `read_file` at 32 MiB, `read_wasm` at 64 MiB, `manifest.toml` at 1 MiB, icon reads at the icon limit (`GadgetSource::read_file_capped`). Two optional hardenings stay open.

## Install-time WASM check

Staging (`crates/torchsnap-core/src/gadget_install/staging.rs`, around lines 64-74) opens the staged copy, which reads and caps the manifest but never the WASM component. A component that decompresses past the 64 MiB cap is refused only on first activation. A capped `read_wasm()` during staging would reject it at install with a clear error. Cost: one decompression of the component per install.

## Directory sources

`DirectorySource::read_file` reads with `std::fs::read`, which pre-allocates from the real file metadata rather than an archive's claim. Its sources are `Dev` (repo-local, debug builds only) and `Builtin`, which the host trusts, so the default `read_file_capped` of the trait reads the whole file first and then checks its length. Reading with a `take` limit would make it symmetric with the archive source.

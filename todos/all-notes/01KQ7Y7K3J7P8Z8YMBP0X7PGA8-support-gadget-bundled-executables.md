---
title: "Support gadget-bundled executables"
kind: feature
component: gadget-host
tags: [security, macos, capabilities]
---
# Support gadget-bundled executables

Gadgets cannot yet ship and run their own executables. The v1 `command` host interface supports system binaries only, either absolute paths (`/usr/bin/mdfind`) or bare names resolved against the fixed `PATH` the command capability sets for the child (`mdfind`; the host's own `PATH` is not inherited, ADR 0021). Gadget-bundled binaries (`${gadget-archive}/helper`) are deliberately excluded from v1, because they need more infrastructure than was worth gating the v1 release on. Bundled binaries also need gadgets to know which platform they run on; the `platform` host interface (`current-os`, `current-arch`) provides that.

## Context

Bundled executables let gadgets ship narrow, purpose-built tools (a Rust binary that scrapes a particular API, a Go binary that handles an OS-specific quirk, a packaged `ffmpeg` subset) rather than depending on the user having the right tool at the right version. They matter most for gadgets that need binaries macOS and Linux distributions do not ship by default.

## What's missing for bundled executables

1. **Archive format honours executable bits.** The `.torchsnap` archive must keep the executable bit and the extraction must apply it. Checked on 2026-11-20:
   - Packaging keeps it. The `package-gadget` recipe (`just/gadgets.just`) packs with `zip -r`; macOS's Info-ZIP `zip` 3.0 records each file's Unix mode (`zipinfo` shows `-rwxr-xr-x  3.0 unx` for a 0755 file packed that way, and `-rw-r--r--` for the files of the bundled archives). The mode comes from the file on disk, so a helper in the repository needs its executable bit tracked by git.
   - The host extracts nothing today. An installed archive is copied as a whole (`publish` in `crates/torchsnap-install/src/archive_ops.rs`), and `ArchiveSource` (`crates/torchsnap-gadget-services/src/gadget_source/source.rs`) reads entries out of the zip with `by_name`. The extraction this item needs is new code.
   - The `zip` crate in `Cargo.lock` (9.9.0 on 2026-12-05; the extract code below was read at 9.6.0 and not re-read) applies Unix modes on extract: `ZipArchive::extract` (`src/read/extract.rs`) sets each entry's permissions after its children. Whether it masks setuid, setgid and group or other write bits is not checked; for an untrusted archive the extraction should apply only a masked mode (for example `& 0o755`), with a test that a 4755 entry lands as 0755.
2. **`binary` field accepts `${gadget-archive}/...` paths.** The manifest parser must canonicalize the path against the gadget's archive root (using the same lexical and canonicalize idiom as `path-under` constraints) and verify at gadget load time that the binary exists and is marked executable. Reject loudly if not.
3. **Cross-platform binary selection.** Gadgets shipping bundled binaries need per-platform builds. Two patterns to choose between:
   - **Manifest-level platform tables**: separate `[[permissions.command]]` entries per platform, with the host picking the matching one at load time.
   - **Path templating with platform tokens**: `binary = "${gadget-archive}/bin/${platform}/${arch}/helper"`, where the host substitutes the tokens. The manifest is simpler, but the gadget side must follow a more conventional layout.
4. **Quarantine attribute handling on macOS.** Binaries extracted from a `.torchsnap` archive carry the `com.apple.quarantine` attribute on macOS, and LaunchServices or `execve` refuse to run them without user approval. Extraction must strip the attribute (the `xattr -d` equivalent) for gadget-bundled binaries the user has already consented to install.
5. **Code signing on macOS.** Apple Silicon refuses to execute unsigned binaries in many configurations. Gadgets shipping binaries on macOS will likely need ad-hoc signing at build time (`codesign --sign -`), or the host has to sign on extraction. Investigate before committing to a pattern.

## Out of scope

- General read and write filesystem access for gadgets. Bundled binaries read their own argv inputs through the normal command request (`command::run_async` in the SDK since step R3 of the GPUI rewrite removed the blocking `command::run`). Gadgets gain no new filesystem capabilities through this work.
- Dynamically downloaded binaries. The bundled binary must come from the gadget archive (signed and consented to as part of the gadget install flow). A gadget that pulls an executable down at runtime via `http::fetch_async` and tries to run it must remain *not* possible.

## Follow-on work

- Enables gadgets that ship purpose-built tools rather than relying on system-installed binaries.

## Decisions

Jakob, 2026-11-21: item 3 uses manifest-level platform tables, and item 5 has the gadget author sign at build time. Both are a first choice: revisit them before the gadget API is declared 1.0, once a real gadget ships its own binary, since it is not yet clear the scheme works well in practice.

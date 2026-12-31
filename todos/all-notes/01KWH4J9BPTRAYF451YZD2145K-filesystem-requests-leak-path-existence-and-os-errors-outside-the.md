---
title: "Filesystem requests leak path existence and OS errors outside the allowlist"
kind: bug
component: gadget-host
impact: low
tags: [security, capabilities]
---
# Filesystem requests leak path existence and OS errors outside the allowlist

`resolve_request` canonicalizes the path before it checks the allowlist, and it returns a different error depending on what canonicalization hit. A gadget can therefore tell absent paths from present but denied ones and read OS error text. (Reading back real home and symlink paths from the denial message, the third leak of the original review, is gone: since `39af93dd` the denial carries a fixed text.) The same order also leaks existence inside an allowed symlink's target. The gadget must already hold a read grant, so this is reconnaissance only, and it is low in impact.

## Problem
Read in the code, not reproduced; rechecked at HEAD (2026-12-05).
`resolve_request` calls `canonicalize` on `allowlist.on_disk(path)` (the
path a gadget names mapped to its place on disk, the identity outside
tests). A path the allowlist matches that lies in Torchsnap's own
directories is `denied` too, with a text of its own. The Rust error type is
`FilesystemCapError` and the WIT case is `denied` (it was
`permission-denied` when this todo was written).

`resolve_request` (`crates/torchsnap-gadget-services/src/caps/filesystem.rs`) does the
existence-revealing `std::fs::canonicalize(path)` *before* consulting
the allowlist, and returns a **different `FilesystemCapError` variant
depending on what canonicalize hit**, even for paths the gadget has no
grant on:

```rust
validate_request_path(path)?;                        // invalid-path (uniform)
let canonical = match std::fs::canonicalize(path) {
    Ok(c) => c,
    Err(e) if e.kind() == NotFound => return Err(NotFound),
    Err(e) => return Err(Io(e)),
};
if !allowlist.globset.is_match(&canonical) {
    return Err(Denied("the path is outside the paths the gadget may use".into()));
}
if allowlist.own_files.keep_out(&canonical) {
    return Err(Denied("the path lies in Torchsnap's own files".into()));
}
Ok(canonical)
```

The variant survives the WIT bridge (`From<FilesystemCapError> for FsError` in
`crates/torchsnap-gadget-runtime/src/runtime/host/fs.rs`, where `Io` becomes
`io(source.to_string())`) as a distinct `fs-error` case, so the guest observes it through
`read_file` and `metadata`. (`file_exists` collapses to
`bool` and is not an oracle, but a gadget just uses
`read_file` or `metadata` instead.)

## Impact

### Exact leak enumeration (path *outside* the allowlist)
The WIT doc (`fs-error` in the `filesystem` interface of
`gadgets/gadget-sdk/wit/deps/host/host.wit`, the `torchsnap:host` package)
itself spells out three distinguishable outcomes. Invalid syntactic paths (`..`, `.`, `//`, NUL) are rejected
uniformly as `invalid-path` before any I/O, and they leak nothing. For a
syntactically clean absolute path:

1. **`not-found`**: some component of the path is absent (the classic
   existence bit).
2. **`denied(msg)`**: the *fully resolved* path exists
   (canonicalize succeeded) but is not allowlisted: the existence bit,
   since every component exists and is searchable. The message no longer
   leaks the canonical path; it is a fixed text since `39af93dd`.
3. **`io(msg)`**: canonicalize failed with something other than
   `NotFound`, and **`msg` is the raw OS error string** (WIT `io` case). This is the most overlooked leak. `EACCES` on a directory
   component means the path exists but an ancestor is not world-searchable.
   Probing under `/root/...` or another user's `0700` home confirms
   those dirs exist and that the app runs unprivileged. `ENOTDIR` means an
   intermediate component is a regular file. `ELOOP` means a symlink cycle
   exists.

So the realized oracle is richer than binary: **absent** vs
**present-but-denied** vs
**present-but-unresolvable with OS errno text**. A gadget can enumerate
installed apps (`/Applications/1Password.app`), security tooling,
credential and dotfile presence (`~/.aws/credentials`, `~/.ssh/id_*`,
browser profiles, wallet DBs) and other gadgets' data dirs.

The `metadata` `symlink_metadata` pre-check leaks nothing
extra. Its `is_symlink` result is discarded on every error path. It is a
correctness note only: it reports whether the path the gadget *spelled*
is a symlink, not the canonical target, which matches the WIT contract
of `is-symlink`.

### A symlink-escape existence leak the current code gets wrong
Beyond enumeration of arbitrary paths, the current order leaks
existence *inside an allowed symlink's target dir*. With
`/allowed/link -> /outside` (existing) and request `/allowed/link/secret`,
today `secret` present gives `denied`, and `secret` absent gives
`not-found`. That leaks the existence of `/outside/secret`. The fix below
closes this too.

### Severity: low (top of range)
The gadget must already hold a `[permissions.filesystem]` read grant.
It already reads *some* files, so the bug grants no new read power. It
is recon-only. No file content leaks, and no code executes. The output is
metadata: existence, canonical layout, and component permission and type
state. Its value is realized only when chained. Enumeration is a
targeting primitive for a *second* capability (network exfil, command
execution), or a way to justify a broader grant to the user. That chaining
requirement keeps it out of medium. What pushes it to the top of low
is that the `io` message channel leaks more than existence
(errno state of arbitrary components), and credential-file and installed-software fingerprinting is
genuinely useful. It is formalized as **low**. Low-medium is defensible if
the rubric weighs "meaningfully improves a realistic attack chain."

Residual channel the fix does not close: **timing.** `canonicalize`
does real I/O, so even with unified errors a gadget can time responses to
infer existence. This is a weak side channel, out of scope, and noted as a known
limitation.

## Suggested fix
Goal: for a path not under any allowlisted root, return **one
indistinguishable error (`denied`) with a payload that
reveals nothing new**, whether or not the leaf exists. Preserve
`not-found` *only within* the gadget's own allowlisted roots, which is
the legitimate "does my allowed file exist" case. Do not reintroduce a
symlink escape.

Key idea: decide allowlist membership on the path's *effective
canonical form*. Canonicalize the **deepest existing ancestor**
(resolving symlinks in every existing component), and append the
guaranteed-nonexistent trailing components lexically. Because
`validate_request_path` already rejected `..` and `.`, and nonexistent
components cannot be symlinks, the lexical tail is safe. The allowlist
gate runs on that effective path *before* the leaf's existence is
surfaced.

```
validate_request_path(request)?                 // unchanged: invalid-path

let mut suffix: Vec<OsString> = vec![];
let mut cur: &Path = Path::new(request);
let base: PathBuf = loop {
    match std::fs::canonicalize(cur) {
        Ok(base) => break base,                 // resolves all symlinks in the prefix
        Err(e) if e.kind() == ErrorKind::NotFound => {
            let Some(name)   = cur.file_name() else { return deny(request) };
            let Some(parent) = cur.parent()    else { return deny(request) };
            suffix.push(name.to_os_string());
            cur = parent;
        }
        // EACCES / ENOTDIR / ELOOP / anything non-NotFound: cannot resolve
        // through `cur`, so cannot prove the path is inside an allowed root,
        // and must not treat an unresolvable component lexically (could be a
        // symlink -> escape). Deny uniformly; never surface the OS error.
        Err(_) => return deny(request),
    }
};

let mut effective = base;
for name in suffix.iter().rev() { effective.push(name); }

if !allowlist.globset.is_match(&effective) {
    return deny(request);                       // out-of-allowlist: same whether leaf exists or not
}
if allowlist.own_files.keep_out(&effective) {
    return Err(own_files_denied());             // same whether the leaf exists or not
}
if !suffix.is_empty() {
    return Err(FilesystemCapError::NotFound);       // allowed root, leaf missing
}
Ok(effective)                                    // fully exists AND allowed

// deny() => FilesystemCapError::Denied with today's fixed text,
//           never the resolved canonical path.
```

`own_files_denied()` is the `Denied` with the text `resolve_request` gives
for Torchsnap's own files. The check runs before `not-found`, so a gadget
cannot tell which files exist there.

Why each piece matters:
- Fully existing paths are unchanged. The first iteration is
  `canonicalize(full_path)`, and on `Ok` the suffix is empty and
  `effective == canonical`. Existing passing tests keep passing.
- The existence oracle is closed. An out-of-allowlist path returns
  `denied` whether the leaf exists (first `Ok`, unmatched)
  or is missing (walk up, unmatched). The result is uniform.
- The symlink escape via a nonexistent leaf is closed. For
  `/allowed/link -> /outside` and request `/allowed/link/secret`, both a present and an
  absent leaf walk to `base=/outside`, `effective=/outside/secret`, unmatched,
  giving `denied`. The result is uniform.
- The `io` leak is eliminated for the gate. Non-`NotFound` canonicalize errors
  (`EACCES`, `ENOTDIR`, `ELOOP`) become `denied`. Deny-by-
  default is the only *safe* choice, since walking past an unresolvable
  component and appending it lexically would risk treating an
  unresolved symlink as a plain name (an escape).
- The message payload stays neutral. `deny()` keeps the fixed text
  `39af93dd` introduced (it names no path, since a requested path can come
  from what a person typed and the text reaches the log file), never the
  resolved canonical path, which would disclose home and symlink layout.
- **Do NOT use `Path::exists()` for the ancestor walk.** `exists()`
  follows symlinks and returns `false` on any error including
  `EACCES` and `ELOOP`. That conflates "unresolvable" with "absent", and it lets
  an unresolved symlink component be appended lexically, which reintroduces
  the escape. The compile-time helper `canonicalize_pattern`
  (`filesystem.rs`) uses an `.exists()` walk on *trusted* manifest patterns at
  load. That is lower risk, but it is the same latent pattern, so flag it as a
  follow-up hardening note.
- Branch only on `NotFound` versus everything else. This avoids any dependency on the newer
  `ErrorKind::NotADirectory` or `FilesystemLoop` and is portable. `file_name()`
  or `parent()` returning `None` means the walk reached the filesystem root
  without an existing ancestor (pathological), so deny.

Doc changes to accompany the fix (`gadgets/gadget-sdk/wit/deps/host/host.wit`,
the `filesystem` interface): update `denied`. It no longer implies the
path "exists", since it covers exists-but-denied and
missing-outside-allowlist alike. Update `io`: it no longer covers
canonicalization failures, only post-gate read and metadata failures on
*allowed* files. Correct the call-time contract above the interface,
which documents the vulnerable canonicalize-then-match order.

Post-gate residual (minor, optional): `read_file` and
`metadata` still map non-`NotFound` I/O to `io(e.to_string())`,
echoing OS strings. That path runs only on *allowed* files, so it
is not the oracle. Masking those too is cheap defense in depth for zero
OS-string egress.

## Tests to add
1. Oracle closure (core regression): an existing out-of-allowlist path
   and a nonexistent out-of-allowlist path both return
   `Denied`.
2. `io` masking: an `ELOOP` (mutual symlinks `a -> b`, `b -> a`) and an
   `EACCES` (`0000` ancestor dir) outside the allowlist should assert
   `Denied`, not `Io`.
3. Message neutrality: the `Denied` payload is the fixed text
   for every case above and contains neither the request nor the resolved
   canonical path (e.g. no `/private/var` for a `/var/...` probe).
4. Nonexistent-but-allowed still gives `NotFound` (add a `**` or multi-segment
   variant beyond the existing simple case).
5. Symlink escape with a nonexistent leaf: `/allowed/link -> /outside`,
   request `/allowed/link/missing` gives `Denied`, plus the
   existing-leaf twin, both `Denied`.
6. Depth note: a deep nonexistent path issues O(components)
   `canonicalize` syscalls, bounded by `PATH_MAX`. This is not a real DoS.
   Mention it as a known cost rather than adding a cap, or add an explicit
   component limit if desired.

## Files
`crates/torchsnap-gadget-services/src/caps/filesystem.rs` (`resolve_request`, the fix
site, and its tests; `canonicalize_pattern` and its `.exists()` walk),
`crates/torchsnap-gadget-runtime/src/runtime/host/fs.rs` (bridge),
`gadgets/gadget-sdk/wit/deps/host/host.wit`, `filesystem` interface
(contract to update).

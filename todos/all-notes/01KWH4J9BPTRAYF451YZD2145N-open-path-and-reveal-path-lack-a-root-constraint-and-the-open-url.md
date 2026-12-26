---
title: "open_path and reveal_path lack a root constraint, and the open_url wildcard skips URL parsing"
kind: bug
component: gadget-host
impact: high
tags: [security, capabilities]
---
# open_path and reveal_path lack a root constraint, and the open_url wildcard skips URL parsing

The opener capability gates `open_path` and `reveal_path` on a plain boolean and passes the path to the OS opener unchanged, so a granted gadget can launch any installed application and open any existing file. The `*` scheme wildcard for `open_url` short-circuits before URL parsing, which re-enables `file://` URLs and deep-link schemes that the opener ADR rejected. The fix is to root-scope the paths and to parse URLs before checking schemes.

## Problem
Read in the code, not reproduced.

`OpenerCap` gates `open_path` and `reveal_path` on a plain boolean and
passes the path verbatim to the backend. `open_url`'s `*` wildcard
short-circuits before URL parsing (`check_scheme` in `crates/torchsnap-gadget-services/src/caps/opener.rs`).

Backend chain: `OpenerCap::open_path` and `OpenerCap::reveal_path` in
`crates/torchsnap-gadget-services/src/caps/opener.rs` check the boolean grant and
that the path is absolute (`check_absolute`), then call the platform
backend, `crates/torchsnap-platform/src/macos/opener.rs` on macOS and
`crates/torchsnap-platform/src/linux/opener.rs` on Linux (`XdgOpener`, which
walks the launchers of the `open` crate). The host binding
`crates/torchsnap-gadget-runtime/src/runtime/host/opener.rs` adds one check of
its own: since ADR 0077 it refuses a WASM gadget's call with `denied` unless
the user acted in the last 30 seconds. That limits when a gadget can use the
hole, but it checks neither the path nor the scheme. On macOS
`MacOpener` runs `/usr/bin/open -- <path>` (`open_path_via`),
`/usr/bin/open -- <url>` (`open_url_via`) and `/usr/bin/open -R -- <path>`
(`reveal_path_via`). The URL or path is one argv token after the
end-of-options marker, so it cannot be read as an option such as `-a`.
Neither the cap nor the backend checks that the path exists or
canonicalizes it; `open(1)` itself fails for a missing file.

## Impact

### `open_path` ceiling (medium standalone)
What `/usr/bin/open` or `xdg-open` does with an existing path:
- A `.app` bundle (macOS): LaunchServices launches the app, which runs its
  Mach-O. This is a real app launch.
- A `.desktop` file (Linux): many environments execute its `Exec=` line.
  This is a real launch.
- A raw Unix executable (`/bin/sh`, an ELF or Mach-O) is **not** exec'ed. It is
  handed to the default handler for that file type. Opening `/bin/sh`
  does not spawn a shell. "Can launch executables" is accurate for bundles and
  `.desktop` launchers, and misleading if read as "runs any binary."
- A document (pdf, html, docx) opens in its default app. `.html` opens in
  the browser, which is a mild local-file or phishing vector, not an exec.

With a gadget holding `open-path = true` and no gadget-controlled file
on disk (gadget assets and WASM are served in-memory from the
archive, not extracted), the ceiling is: **launch any installed
application and open any existing file or document with its default
handler.** That means launching a password manager, opening Mail to compose a message,
launching System Settings, or opening any readable user document. On Linux it can also trigger an existing `.desktop`. This is meaningful abuse, but it is **not arbitrary
code execution on its own**. The gadget can only open things that
already exist, and it cannot pass arguments to what it launches.

Chains that raise it to code execution (then **high**):
- Adding a `[permissions.filesystem]` write (if and when write lands), or a
  `[[permissions.command]]` able to create a file, lets the gadget plant
  a malicious `.command`, `.desktop`, script, or `.app`, and then `open_path` it.
  `open_path` is the trigger, and the write primitive is payload delivery.
- Any future asset-extraction-to-disk feature raises `open_path`'s
  ceiling automatically, because the gadget would then control an on-disk
  file. This is a standing dependency to flag.

### `open_url` `*` wildcard (medium, a footgun)
`check_scheme` returns `Ok(())` on `"*"` before `url::Url::parse`
(`check_scheme` in `opener.rs`), so:
- `file:///...` opens an arbitrary existing local file. This is the exact
  vector ADR 0020 names as the reason for the scheme allowlist ("An
  unrestricted `open-url` lets any installed gadget open `file://`,
  `javascript:` or deep-link URLs that trigger actions in other
  applications"). The `*` silently re-enables it.
- A raw path with no scheme (`/Applications/Foo.app`) fails `Url::parse`,
  but `*` short-circuits, so `/usr/bin/open /Applications/Foo.app`
  launches the app.
- Custom and deep-link schemes (`zoommtg:`, `slack:`, `tel:`, `ms-...:`) reach the OS handler and can trigger actions in other apps.
- A bare relative path (`notes.txt`) passes the same way and open(1) resolves it against the working directory of Torchsnap. `open_path` and `reveal_path` refuse every path that is not absolute (`check_absolute` in `crates/torchsnap-gadget-services/src/caps/opener.rs`), so the fix of this route can reuse that check. A test in `crates/torchsnap-gadget-services/src/caps/opener_tests.rs` (`open_url_wildcard_short_circuits_before_url_parse`) pins today's behaviour: `cap_with_schemes(&["*"]).open_url("not-a-url")` is `Ok`.

Under `*`, `open_url` is a **strict superset of `open_path`** for local
content. It does everything `open_path` does, skips the absolute-path
check, and adds the `file://` and deep-link surface. A gadget with
`schemes=["*"]` does not need `open-path=true` at all.

### `reveal_path` (low)
The `reveal_path` backend (`reveal_path_via` in
`crates/torchsnap-platform/src/macos/opener.rs`, `open -R`) selects the
item in a Finder window. It does not canonicalize its input; a path that
does not exist makes `open` fail. It only reveals. It does not launch or
open. The ceiling is confirming that a path exists and popping a Finder or Files window at
it, which is information disclosure at most. Do not conflate it with `open_path`.

### Severity framing
Both `open_path` and `open_url` are explicit install-time grants. The user can see `open-path` or `schemes=["*"]` in the manifest. But
"consent" here is manifest audit, not an interactive dialog (ADR 0020's
consequences: a reviewer or user audits what a gadget opens "from the
manifest alone", and the install review shows it). The
mitigation therefore depends on the user actually reading the manifest. That is
weaker than an interactive per-permission prompt.

**Consistency red flag (a strong argument for the fix):** the `command`
subsystem *bans* opener-class binaries (`open`, `xdg-open`, `start`)
at manifest parse, and redirects authors to `[permissions.opener]
open-path = true` (the module doc of
`gadgets/gadget-manifest/src/permissions/command.rs`, and the
paragraph on opener-class binaries on the docs site, https://docs.torchsnap.app/development/manifest/#opener). The sanctioned replacement for a banned-as-dangerous primitive
therefore applies **no root constraint at all**. Meanwhile `command` itself offers a
`path-under` argv constraint that canonicalizes an argument under a
declared root. The safe path is less constrained than the thing it
replaced. The ADR text this todo was
written against (the Tauri-era ADR, numbered 0037 then) promised that
`reveal-path` would get "Path validation (no traversal, confined to safe
roots)... its own design pass". ADR 0020 as it stands at HEAD (2026-12-05)
says the opposite: "The booleans do not constrain which paths a gadget may
target: a path-root allowlist would not narrow the threat of a malicious
author, since the payload can ship inside the archive itself, and the
legitimate uses need broad access." So the "unmet promise" argument no
longer stands; the argument that the sanctioned replacement of the banned
opener binaries has no root constraint does, and it contradicts that ADR
passage, so a root constraint would amend ADR 0020.

## Suggested fix
**`open_path` and `reveal_path`: add a root allowlist and drop the bare
boolean.** Mirror `[permissions.filesystem]`:
```toml
[permissions.opener]
open-path = ["${xdg-data}/myapp/exports/*", "/Applications/Calendar.app"]
```
Reuse the existing canonicalizing matcher. `crates/torchsnap-gadget-services/src/caps/filesystem.rs`
already has `compile_fs_patterns` (glob `*` and `**`, `${...}` substitution,
prefix canonicalization) and `resolve_request` in `crates/torchsnap-gadget-services/src/caps/filesystem.rs`,
which matches the canonicalized request path against the compiled `FsAllowlist`.
Alternatively, reuse command's `path-under` primitive directly. Canonicalize the
request path and require a declared-root match before forwarding. This
brings `open_path` in line with the rest of the permission model. Filesystem read and command arguments are already root-scoped, and opener is the outlier.
This is a breaking manifest change (bool to list). Given the pre-1.0 status and single-developer ownership, go straight to the list form. If a "launch
anything" tier is genuinely wanted, keep `open-path = true` as an
explicit dangerous tier whose consent surface is framed as "can launch
any installed application and open any file on your system." Stop the docs implying that it is a benign "open with the registered
application." Apply the same root list to `reveal_path`, with lower
priority given its low ceiling.

**`open_url`: remove the pre-parse short-circuit and constrain `*`.**
- Always `Url::parse` first (reject unparseable input), then check the
  scheme. `*` must mean "any *valid* scheme," never "any raw string."
  This kills raw-path and bare-string forwarding, and the accidental
  `open_path` equivalence.
- Hard-denylist dangerous schemes even under `*`: at minimum `file:`,
  and ideally `javascript:` and `data:` too. Better still, drop `*` for
  `open_url` entirely and require explicit scheme enumeration. An
  opener author knows which schemes it opens, and `*` provides little
  legitimate value while silently defeating the allowlist ADR 0020
  designed.
- Manifest parsing already validates the scheme grammar (RFC 3986)
  and lowercases schemes, so the runtime check can be a plain equality.

The least-surprising secure design is root-scoped `open-path` and `reveal-path`
(list form, reusing the fs matcher), plus `open_url` requiring parseable
URLs and explicit non-wildcard scheme enumeration, with
`file:`, `javascript:`, and `data:` denied unconditionally. This makes
opener consistent with `fs` (root-scoped) and `command` (path-under and
the opener-binary ban), and closes the `*` bypass of the ADR's own threat
model.

## Caveats
- `open_path` and `open_url` pass a single argv token after `--`. There is
  no arg injection into the launched app, and a `-flag` token is not read
  as an option. Do not overstate the severity as "run app with attacker
  args."
- Standalone `open_path` is not arbitrary code exec today, because no gadget-controlled file
  exists on disk. It becomes code exec only when
  chained with a write or command grant, or if asset-extraction-to-disk
  is ever added.
- `reveal_path` is reveal-only on existing paths, so it is low. Do not lump
  it with `open_path`.
- macOS and Linux differ. `.app` launch is macOS, and `.desktop` execution
  is Linux. Both open documents.

## Files
- `crates/torchsnap-gadget-services/src/caps/opener.rs`, `OpenerCap` (cap logic) and
  `check_scheme` (the `*` short-circuit)
- `crates/torchsnap-platform/src/macos/opener.rs` (the macOS backend that
  opens and reveals with `/usr/bin/open --`)
- `crates/torchsnap-platform/src/linux/opener.rs` (the Linux backend)
- `gadgets/gadget-manifest/src/permissions/opener.rs` (bool grants, no roots)
- `crates/torchsnap-gadget-services/src/caps/filesystem.rs` (`FsAllowlist` and `resolve_request`, reusable for the root-scoped matcher; `compile_fs_patterns` and
  `canonicalize_pattern` for pattern compilation)
- `gadgets/gadget-manifest/src/permissions/command.rs`
  (opener-binary ban in the module doc and the parser, `path-under`
  primitive)
- `docs/adr/0020-gate-opener-and-http-calls-by-manifest-allowlists-and-leave-a-gadget-s-own-assets-ungated.md`
  (the opener paragraph of its Decision: scheme allowlist, booleans that
  do not constrain paths, and why)
- https://docs.torchsnap.app/development/manifest/#opener (the `[permissions.opener]` examples
  with `open-path = true` and the opener-class binary paragraph; doc
  framing to correct)

## Also found by Fable

Added in the simplification review of 2026-11-29, as a simpler way to close the first half of this todo.

No WASM gadget of the repository calls `open-path` or `reveal-path`, and no manifest grants them (`rg 'open_path|reveal_path' gadgets/<each gadget>/src` and `rg 'open-path|reveal' gadgets/*/manifest.toml` find nothing, 2026-11-29). The only caller is the native app launcher (`crates/torchsnap-builtin-gadgets/src/app_launcher.rs`), which reveals the applications it discovered itself and is trusted code. It asks for `reveal_path` only and launches through `InstalledApps::launch`, so nothing calls `OpenerCap::open_path` any more (2026-12-26).

So the missing root constraint is a hole in a door nobody walks through. Instead of designing roots for it, take `open-path` and `reveal-path` out of the WIT `opener` interface, the SDK and the manifest's `[permissions.opener]` (a hard cut before 1.0, ADR 26). `OpenerCap` keeps `reveal_path` for the app launcher. When a WASM gadget needs to open or reveal a file, the constraint can be designed for that gadget's real paths.

What would be lost: a third-party gadget cannot open or reveal a path until then. The `open-url` half of this todo is untouched by this.

## Discussion of 2026-12-03

### Facts

Checked against the code on 2026-12-26.

- The cap is `crates/torchsnap-gadget-services/src/caps/opener.rs` (`open_path`, `reveal_path`, `check_absolute`). It checks the boolean grant and that the path is absolute, with no canonicalisation, existence check or root check, then hands the path to the platform's opener. The host binding for WASM gadgets first asks for a user action in the last 30 seconds (ADR 0077). The absolute-path check landed already, so the relative-path concern is gone for `open_path` and `reveal_path`. It still holds for `open_url`.
- The manifest's `[permissions.opener]` has a `schemes` list and the booleans `open-path` and `reveal-path`.
- Callers: only the native app launcher (`app_launcher.rs`: `schemes ["*"]`, `open_path: false`, `reveal_path: true`) on the app paths it discovered itself. The system preferences gadget requests both false. Host UI paths (logs, settings) go through `OpenerJobs`, not the cap. No bundled WASM gadget uses them: every bundled `[permissions.opener]` lists schemes only (bangs and open-url: http, https; template: https).
- What a WASM gadget with the grant can do: open any existing absolute path in its default app, launch any `.app`, open a `.command` (runs in Terminal). It passes no arguments. Reveal only selects a file. Code execution needs a way to put a file on disk, the same chain as the cache bug (todo 01KWH4J9BPTRAYF451YZD2145J).
- `schemes = ["*"]` lets `open_url` open local content: `check_scheme` returns Ok for `*` before parsing. This needs its own fix whatever is chosen below.
- The Tauri-era ADR promised "its own design pass" for `reveal-path`. ADR 0020 at HEAD makes no such promise (see above), so this point is dropped.

### Options

| Option | Defends against | Costs |
|---|---|---|
| 1 remove `open-path` and `reveal-path` from the WIT, SDK and manifest; the cap keeps `reveal_path` for the app launcher | The whole WASM surface | Third-party gadgets lose both until a real design exists. A hard cut, fine before 1.0 (ADR 26). Nothing bundled breaks. |
| 2 allowed roots as a manifest list, with the canonicalising matcher of the filesystem cap | Arbitrary files and apps | Manifest break (bool to list). Cannot cover paths handed over at run time. |
| 3 own storage directory plus paths the host handed over or the user picked | Same as 2, without the manifest burden | Needs tracking of handed paths. Product design. |
| 4 canonicalise, then check the root, refuse symlinks leaving it | Symlink escape | A part of 2 and 3, not an option alone. |
| 5 keep `true` as an honest "open any file and app" tier | nothing | Today's behaviour, labelled. |

### Lead's recommendation

Option 1 now: remove `open-path` and `reveal-path` from the WIT, SDK and manifest for WASM gadgets, and keep `reveal_path` in the cap for the native app launcher. Design roots (2, 3, 4) when a real gadget needs them. The reason is that no WASM gadget walks through this door, so designing roots now would be guesswork about paths nobody uses. Fix the `open_url` hole separately: parse the URL first and refuse `file:`, so `*` means any valid scheme except `file:`.

### Jakob's decision

asqr round 177 (2026-12-03): later, after the discussion. Neither the removal nor the `open_url` fix is scheduled yet.

## Decisions

- 2026-12-26, Jakob: stays in the normal backlog, with no release it is due for.
- 2026-12-08, Jakob (asqr round 232): to be fixed before third-party gadgets are promoted. Both holes were in 0.16 already, and both need a third-party gadget with a grant.

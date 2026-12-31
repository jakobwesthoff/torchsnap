# 69. Name the systems a gadget runs on in a platforms key of the manifest and cut the gadget API at 0.16

Date: 2026-12-11

## Status

Accepted

Amended by [75. Watch and write the clipboard of macOS and Linux through one platform service](0075-watch-and-write-the-clipboard-of-macos-and-linux-through-one-platform-service.md): the clipboard history runs on Linux too, and no built-in gadget names its systems.

Amended by [123. Run every gadget as a WASM component](0123-run-every-gadget-as-a-wasm-component.md): a gadget names its systems only in its manifest, as none is registered from code.

## Context

The Awake gadget drives Amphetamine, which exists on macOS only, and
the Clipboard gadget has a backend for macOS only. On Linux both had to
stay out of the launcher and out of Settings. Neither the manifest nor
the registration of a built-in gadget had a way to say which systems a
gadget runs on.

Awake is a WASM gadget with a manifest. Clipboard is a built-in gadget
compiled into the app, with no manifest, so a manifest key alone cannot
hide it.

## Decision

**The key.** `[gadget]` of the manifest takes `platforms`, a list of
`"macos"` and `"linux"`, for example `platforms = ["macos"]`. It is a
plain list, `Vec<GadgetPlatform>` in `torchsnap-gadget-manifest`. A
manifest without the key runs on every system. An empty list and an
unknown value fail the manifest load. Awake declares
`platforms = ["macos"]`.

**One type and one check for both kinds of gadget.** `runs_on` answers
whether a list includes the system the app runs on. A system that
`GadgetPlatform` does not name (Windows) runs only a gadget with an
empty list, which is a gadget without the key. A built-in gadget names
its list at its registration in `register_builtin_gadgets`, as a value of
the same type, since it has no manifest. Clipboard names
`GadgetPlatform::Macos`.

**What happens on a system the list leaves out.**

- At load, the loader skips a WASM gadget with an Info record in its
  console ("Skipped <id> <version>: it runs on macOS only"). A skipped
  gadget is not a load failure, so Settings does not list it. Its id and
  display name stay reserved.
- A built-in gadget that is left out is not registered and gets the same
  kind of Info record.
- The install review refuses the gadget with "This gadget runs on macOS
  only." (`platform_problem` in `torchsnap-install`, called from `decide`).

**Gadget API 0.16.** A new manifest key is a change of the manifest
schema, so the gadget API takes the next minor: the WIT packages, the
SDK crates and `GADGET_PACKAGE_API` and `HOST_PACKAGE_API` move from
0.15 to 0.16, and every manifest in the repository declares
`api = "0.16"`. At 0.x the runtime matches an import only to the same
minor (ADR 26), so a gadget built for 0.15 does not load until it is
built again with `api = "0.16"`. This holds on macOS too. API changes are
allowed before 1.0.
`manifest-schema.json` lists `platforms` with the values `macos` and
`linux`.

## Consequences

- Awake is absent on Linux and loads as before on macOS.
- Clipboard is not registered on Linux and is registered on macOS.
- A gadget author can set `platforms` in a manifest. The CHANGELOG names
  the key and the API bump for gadget authors.

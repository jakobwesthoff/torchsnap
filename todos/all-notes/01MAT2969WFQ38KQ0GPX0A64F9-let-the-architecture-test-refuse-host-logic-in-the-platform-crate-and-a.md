---
title: "Let the architecture test refuse host logic in the platform crate and a crate nobody entered"
kind: improvement
component: project
origin: review
tags: [cleanup, testing]
---
# Let the architecture test refuse host logic in the platform crate and a crate nobody entered

From the cleanup review of 2026-12-26. One reviewer found both gaps in `crates/torchsnap-architecture/tests/architecture/`. Read in the code, not tried. The test should catch what ADR 0033 already says, so no decision changes.

## Gap 1: the platform crate

ADR 0033, "Layering and bans", says "`torchsnap-platform` stays free of the crates of the family." The `CrateRule` of `torchsnap-platform` in `dependencies.rs` bans only `gpui*`, `torchsnap-gadget-host`, `torchsnap-ui` and `torchsnap-app`. A dependency on `torchsnap-base`, `torchsnap-storage` or `torchsnap-gadget-services` would pass. Today its only normal dependency in the workspace is `torchsnap-clipboard`, which has none itself. So this should pass at once:

    CrateRule {
        name: "torchsnap-platform",
        transitive_bans: &["gpui*", "torchsnap-*"],
        may_use: &["torchsnap-clipboard"],
        direct_bans: &[],
    },

Add a planted test with a platform crate that depends on `torchsnap-base`, and change the platform row of the table in `docs/development.md`, "The architecture rules".

## Gap 2: a new crate

`CRATES` in `workspace.rs` repeats the 17 directories of `crates/` by hand. A crate somebody forgets there gets no check of the licence header, of terminal prints and of default features that turn on test support. Nothing fails.

- Let `source_crate_dirs()` read the directories below `crates/` that hold a `Cargo.toml`, and delete `CRATES`. No TOML parser is needed. `GADGET_WORKSPACE_CRATES` stays.
- Let the dependency test fail for a crate below `crates/` that has a row in neither `CRATE_RULES` nor `CORE_FAMILY_LAYERS`. All 17 have one today. `helper_crate_violations` does the same for helper crates already.
- `README.md` of the architecture crate tells people to add a new crate to `CRATES`. Take that out.

## Done when

`cargo test -p torchsnap-architecture` passes, and both planted violations are seen to fail.

## Against it

A new crate is rare, and `tools/draw-crates` already makes `just test-tools` fail for a member it does not know. But that check says nothing about the rules above.

Effort: small.

## Relations

- Relates to: [Check the dependency rules for the Linux target as well](01M9X6EC5F8HXA3JYJWR1X2RNG-check-the-dependency-rules-for-the-linux-target-as-well.md), same file, good to do together
- Relates to: [Move the service traits the built-in gadgets and the platform crate share into a small trait crate](01M8MJN4F1P8QYT5VGHECMVA8G-move-the-service-traits-the-built-in-gadgets-and-the-platform-crate.md), whose trait crate would join `may_use`

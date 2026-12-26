---
title: "Check the macOS resource names against the packaging list instead of a second copy"
kind: refactor
component: platform
status: needs-discussion
impact: low
origin: review
tags: [cleanup, macos]
---
# Check the macOS resource names against the packaging list instead of a second copy

From the cleanup review of 2026-12-26, found by one reviewer. Read in the code, not tried.

## Changes a decision

ADR 0065 says "`REQUIRED_RESOURCES` stays the list of the macOS bundle", and ADR 0042 says that `required-resources.txt` and `REQUIRED_RESOURCES` list the licence file. The constant has no user outside tests: it repeats `packaging/macos/required-resources.txt` line by line, and a test compares the two. The Linux side does without it: `every_name_is_required_by_the_linux_bundle_check` reads `required-files.txt` directly. An amending ADR would say that the packaging file is the list of the macOS bundle and that a test checks every `ResourceName` against it.

## Proposal

Delete `REQUIRED_RESOURCES` (`crates/torchsnap-platform/src/resource_name.rs`) and its export, and the test `required_resources_equal_the_packaging_list`. Let `every_name_is_required_by_the_bundle_check` read the file as the Linux test does. Update step 2 of the "add a runtime file" list in `docs/development.md`. A new runtime file then needs one list entry less.

What is lost: a line removed from `required-resources.txt` that no `ResourceName` covers (the licence texts, the icons) is no longer noticed by a unit test. `tools/verify-bundle` only checks what the file lists. That is the case for keeping the constant.

## To decide

Remove it, or keep the second list as a guard for the entries without a `ResourceName`. Recommendation: remove it. The same guard does not exist on Linux, and the file is as easy to review as the constant.

Effort: small.

---
title: "Correct what the gadget template teaches"
kind: improvement
component: gadget-sdk
origin: review
tags: [cleanup, simplification]
---
# Correct what the gadget template teaches

Two reviewers of the cleanup review of 2026-12-26 found independently that `gadgets/com-example-template` shows things a new gadget should not copy. Read in the code, not tried. Changes the template and the docs, not the SDK.

## What to change

- **Settings.** Comments in `start` and at `SettingChanged` advise authors to read a setting into a field and to refresh the field on the event. Reading it at its use with `settings::get_or` is one line and cannot be stale. Say that, and name `SettingChanged` for a gadget that has to act on a change, as ZeroTier does when the token changes.
- **An unused command.** No row and no view sends `Command::OpenUrl`. Still, the template has the handler, three tests and a `[permissions.opener]` entry for it. Whoever copies the template gets a permission without a use. Remove all of it. The docs page `development/search.mdx` shows how to open a URL.
- **Stats items.** The manifest says a `stats` item "names the message the gadget answers with", and a comment in `src/lib.rs` speaks of its `message` value. The key is `id`.
- **Name.** The type is `TemplatePlugin` and variables are called `plugin`. ADR 0023 calls plugins gadgets. `TemplateGadget` fits.

## Price in the docs

torchsnap-docs, branch `next`:

- `development/your-first-gadget.mdx`, `development/search.mdx` and `development/gadget-ui/views.mdx` name `TemplatePlugin`.
- `development/interfaces/exports.mdx` recommends reading settings into fields, in the list under `start` and in "Setting changes".

The template's `README.md` names the type too.

## Watch out

`crates/torchsnap-gadget-runtime/src/manifest/tests.rs` reads the template's manifest. The docs gallery screenshots show the template in the settings; check whether they show its permissions.

Effort: small.

## Relations

- Relates to: [Publish the gadget template as a standalone repository](01KNACEFG5FCD6P7ZRHGM2CA09-publish-the-gadget-template-as-a-standalone-repository.md), better done before that
- Relates to: [Add a reason column to the template enable_log](01M4HJWT9VZW43CS4QZM4B42RZ-add-a-reason-column-to-the-template-enable-log.md), same files

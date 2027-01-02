---
title: "Look at the file structure of every crate outside the app"
kind: investigation
component: project
status: needs-discussion
origin: discussion
tags: [cleanup]
---
# Look at the file structure of every crate outside the app

Each crate of the root workspace gets a look at how its files and folders are arranged, one crate at a time, so that somebody who searches for a thing finds it at the first try. `crates/torchsnap-app` was looked at on 2027-01-01 and has its own order. `crates/torchsnap-gadget-host` has a todo of its own (see Relations) and comes first, directly after the app. For every other crate the question is open whether anything needs to change. Agree on the result for a crate before moving its files.

## What to judge by

These rules were agreed for the app on 2027-01-01. They hold for the other crates where they fit:

- The measure is finding things: somebody looks once, in the obvious place, and is right.
- A file lies with the thing it belongs to. What belongs to one part lies in that part's folder, and only what belongs to none lies in a shared folder.
- Parts of the same kind look the same inside: the same file names for the same jobs.
- One word has one meaning. In the app, a folder `views/` held no view and `models/` held files that are no models. Such names mislead more than a long folder does.
- A folder has one kind of content. A file that holds two kinds is split.
- A large file is split where the meaning asks for it, never only for its size. Files are not merged or cut to save lines.
- A subfolder is made when several files together are one thing. A single file stays a file.
- No files for symmetry only, no empty layers, no new traits or types just for the layout.
- No new architecture test that enforces a layout. Rules that prevent real mistakes, such as which crate may depend on which, stay.
- Moves and changes of code are separate commits, so git follows a renamed file. A move changes no behaviour.

The app's order itself (windows, components, models, services, ports, adapters) does not fit here: these crates have no windows, models or ports.

## First impressions

From folder lists and the heads of some files, read on 2027-01-01. The bodies were not read.

- `torchsnap-ui` (about 24 700 lines without tests) is sorted by kind of component: `controls/`, `layout/`, `overlay/`, `scroll/`, `text/`, `primitive/`, `theme/`. It has about a dozen loose files in its root, such as `a11y.rs`, `a11y_text.rs`, `flex.rs`, `focus_ring.rs` and `roving.rs`.
- `torchsnap-gadget-runtime` (about 17 400) has `bridge/` and `runtime/` with `runtime/host/`, and about 14 loose files. `ui_tree`, `view_images`, `view_markdown` and `session_types` could go into one folder for views. Its `bridge/` is the bridge to the WASM gadget, while the app's `bridge/` crosses between threads, so one word has two meanings.
- `torchsnap-gadget-services` (about 15 300) is sorted by job: `caps/`, `host_api/`, `images/`, `network/`. `clipboard_watch.rs` and `caps/clipboard_watch.rs` look like a duplicate, but one is the shared watch and the other one gadget's end of it. The names could say so.
- `torchsnap-platform` (about 10 400) mirrors itself: `macos/`, `linux/`, `unsupported/` and `fake/` have the same inside. A good model for "parts of the same kind look the same".
- `torchsnap-base` (about 8 800) is a set of small files with one purpose each.
- The smaller crates, such as `torchsnap-storage`, `torchsnap-clipboard`, `torchsnap-updates`, `torchsnap-install` and `torchsnap-control`, were not looked at.
- Gadgets: the dictionary is sorted by subject (`import/`, `input/`, `search/`, `ui/`), the clipboard manager is flat with telling names. One proposal was a convention that a gadget with more than a handful of files puts what builds its trees into `ui/`.

## Open questions

- Which crates are worth a change at all? For some the answer may be that they are fine.
- Is one look per crate enough, or does one of them need a split of its large files as well?

## Relations

- Relates to: [Split the gadget host's lib.rs into one file per responsibility](01KR3AKQVMTXDN037M7XJKQ820-split-the-gadget-hosts-lib-rs-into-one-file-per-responsibility.md), the first crate to look at

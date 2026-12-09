---
title: "Search and display system contacts in the launcher"
kind: feature
component: gadgets
status: needs-discussion
horizon: someday
tags: [privacy, capabilities]
---

# Search and display system contacts in the launcher

The launcher should search system contacts and show contact details.
Contact data is personal and must never leave the local machine, so the
Torchsnap host, not the gadget, owns contact access and search.

## Scope

- Index contacts from the system address book
- Fuzzy search by name, email, phone, company
- Display contact card with photo, name, key details
- Actions: copy email, copy phone, compose email, call (if
  supported)

## Platform considerations

- **macOS**: Contacts.framework (requires permission prompt)
- **Linux**: Evolution Data Server, or CardDAV
- **Windows**: Windows.ApplicationModel.Contacts API

## Privacy

- Requires explicit user permission to access contacts
- Contact data should never leave the local machine
- Index only: no copying of contact data to gadget storage

## Architecture decisions (2026-04-08 discussion)

Gadgets are WASM-sandboxed, so the gadget itself never touches the OS.
The Torchsnap **host** must own contact access and expose a normalized
capability to gadgets. The contacts gadget then becomes a thin
consumer of that capability, the same way other system-integrated
gadgets work.

Proposed host capability surface (to be refined):

- `contacts.list() -> Vec<Contact>`: cached, cheap after first call
- `contacts.search(query, limit) -> Vec<ScoredContact>`: fuzzy, host-side
- `contacts.subscribe_changes()`: later, for live invalidation

Search lives in the **host**, not the gadget: the host owns the
normalized index, fuzzy ranking should not be reimplemented per
gadget, and contact lists are small enough (hundreds to low thousands)
that fetch-all plus an in-memory index is the right strategy on every
platform.

### macOS access option survey

| Option | Verdict |
|---|---|
| **Contacts.framework / `CNContactStore`** via `objc2-contacts` | **Chosen.** Official API, handles iCloud/Exchange/local sources transparently, clean TCC permission model (`NSContactsUsageDescription` + first-call prompt), `CNContactStoreDidChange` Darwin notification for cache invalidation. Bindings are verbose but workable. |
| AppleScript / `osascript` bridge | Rejected. Slow (hundreds of ms per query), brittle, requires Contacts.app, separate Automation TCC bucket. Not viable for launcher-style interactive search. |
| Direct SQLite read of `AddressBook-v22.abcddb` | Rejected. Requires Full Disk Access on the host (much worse UX than the contacts prompt), undocumented schema Apple has changed before, misses unsynced iCloud data. Trades a small permission for a scary one. |
| CardDAV directly | Rejected as primary. Per-account auth, doesn't reflect what the user sees in Contacts.app. Only sensible as a fallback on platforms with no native API. |

Apple's built-in predicates (`predicateForContactsMatchingName:` etc.)
are prefix/substring on name tokens only, with no fuzzy matching. We
fetch-all once, build our own index, and rank ourselves. That is the
value-add over Contacts.app's own search.

### Cross-platform abstraction crate research (2026-04-08)

Researched whether any Rust crate already abstracts native contact
store access across macOS/Linux/Windows so we don't have to write
three backends ourselves.

**Verdict: no viable abstraction crate exists.** We would be the first.

Candidates evaluated:

- **`objc2-contacts`**: raw `Contacts.framework` bindings, macOS/iOS
  only. The ceiling of the macOS Rust ecosystem; nothing wraps it.
- **Pimalaya `io-addressbook` / `cardamum`**: sounds right but isn't.
  Targets CardDAV servers and local vCard directories, not the OS
  contact store. Wrong layer.
- **`mates` / `mates-rs`**: CLI tools over local vCard directories.
  File-based, no OS integration.
- **`vcard`, `ical-rs`, `calcard`**: vCard parsers only.
- **Tauri gadgets**: no desktop contacts gadget exists. Mobile-only
  community gadgets.
- **`windows` crate**: has `Windows::ApplicationModel::Contacts`
  WinRT bindings, but raw, same ergonomics problem as
  `objc2-contacts` on macOS.
- **Linux**: no maintained Rust binding to Evolution Data Server or
  libfolks. Would mean talking D-Bus directly via `zbus`.
- **`google-people1`, `rscontacts`**: REST clients for Google
  Contacts, not local stores.

### Implementation approach

Build a small in-tree abstraction inside the host:

1. Define a `ContactsBackend` trait + normalized `Contact` struct
   (name parts, emails, phones in E.164, org, photo handle).
2. Implement `MacOsBackend` against `objc2-contacts` /
   `CNContactStore`.
3. Defer Linux (`zbus` → EDS) and Windows (`windows` crate →
   `ContactStore` WinRT) backends until those platforms ship.
4. The trait shape must be designed up-front so the deferred backends
   don't force a redesign. Validate the design against EDS and WinRT
   data models on paper before locking it in.
5. Host-side fuzzy index built on first capability use, invalidated
   on `CNContactStoreDidChange`.
6. Expose it to WASM gadgets as a new interface of the `torchsnap:host`
   WIT package (`gadgets/gadget-sdk/wit/deps/host/host.wit`), gated by a
   manifest permission and fail-closed like the other services.

Open questions for the design discussion:

- Photo data: pass through as bytes, file path, or opaque handle the
  gadget resolves later? Bytes are simplest but blow up the
  serialization cost of `list()`.
- Should `search` accept structured filters (only emails, only
  phones) or just a free-text query? Launcher use case is free-text;
  a directory-style "find everyone at company X" use case wants
  structure.
- Permission UX for the macOS prompt: on first gadget install, on first
  search, or a manual "grant access" button in Settings?
- The per-gadget grant is settled by the gadget API plan: consent for a
  privileged host service is a manifest permission shown in the install
  review, for every gadget (decision Q35, section 15 of the gadget UI architecture document attached to the todo "Finish the declarative gadget API and gadget UI rebuild").

### Tests and docs (required before merge)

- Unit tests for the fuzzy index and ranking with synthetic contact
  fixtures (no OS access needed).
- Integration test path on macOS that exercises the real
  `CNContactStore` against a known test contact, gated behind a
  feature flag or env var so CI doesn't need TCC grants.
- Edge cases: contacts with no name, multiple emails/phones,
  non-ASCII names, duplicate entries across sources, very large
  contact lists.
- Doc updates: gadget SDK docs for the new capability, host
  architecture doc for the backend trait, README note about the
  macOS permission prompt.

## Revisit when

No trigger known; reconsider at the next sweep.
